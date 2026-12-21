//! Schema-driven column inference for JSON table arrays.

use alloc::borrow::Cow;
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::vec::Vec;
use core::num::NonZeroU32;

use super::{ColKind, Key, RowSchema, row_key};
use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding};
use crate::diag::location::{Location, Path};
use crate::json::read::ReadCx;
use crate::json::value::Value;
use crate::model::table::OptColumn;
use crate::owned::IntoOwned;
use crate::tsv::table::{parse_opt_rest, u32_of};
use crate::value::text::Raw;

pub(super) enum HeaderToken<'a> {
    Stable(usize),
    Array(usize, NonZeroU32),
    Opt(OptColumn<'a>),
    Unknown(Raw<'a>),
}

pub(super) struct PreparedTable<'a> {
    pub(super) header: Vec<HeaderToken<'a>>,
    pub(super) rows: Vec<Value<'a>>,
    pub(super) kinds: Vec<ColKind<'a>>,
    pub(super) numbers: usize,
    pub(super) opt: usize,
    pub(super) unknown: usize,
    pub(super) has_opt_field: bool,
}

pub(super) fn prepare_table<'a>(
    row_schema: &RowSchema,
    node: Value<'a>,
    at: &Path,
    cx: &mut ReadCx,
) -> Option<PreparedTable<'a>> {
    let Value::Array(rows) = node else {
        cx.report(Code::JsonShape, at, Detail::Expected("an array"));
        return None;
    };
    if rows.is_empty() {
        return Some(PreparedTable {
            header: Vec::new(),
            rows,
            kinds: Vec::new(),
            numbers: 0,
            opt: 0,
            unknown: 0,
            has_opt_field: false,
        });
    }
    if !rows.iter().any(|row| matches!(row, Value::Object(_))) {
        for idx in 0..rows.len() {
            cx.report(
                Code::JsonShape,
                &at.clone().index(u32_of(idx)),
                Detail::Expected("an object"),
            );
        }
        return None;
    }

    let mut out = InferCols {
        header: Vec::new(),
        kinds: Vec::new(),
    };
    infer_columns(row_schema, &rows, at, cx, &mut out);
    let (numbers, opt, unknown, has_opt_field) = count_slots(&out.kinds);
    Some(PreparedTable {
        header: out.header,
        rows,
        kinds: out.kinds,
        numbers,
        opt,
        unknown,
        has_opt_field,
    })
}

struct InferCols<'a> {
    header: Vec<HeaderToken<'a>>,
    kinds: Vec<ColKind<'a>>,
}

fn count_slots(kinds: &[ColKind<'_>]) -> (usize, usize, usize, bool) {
    let (mut numbers, mut opt, mut unknown, mut has_opt_field) = (0_usize, 0_usize, 0_usize, false);
    for c in kinds {
        match c {
            ColKind::Stable(..) => {}
            ColKind::Array { .. } => numbers += 1,
            ColKind::Opt(_) => {
                opt += 1;
                has_opt_field = true;
            }
            ColKind::InvalidOpt(_) => {
                unknown += 1;
                has_opt_field = true;
            }
            ColKind::DupArray { .. } => unknown += 1,
        }
    }
    (numbers, opt, unknown, has_opt_field)
}

fn max_array_lengths(schema: &RowSchema, rows: &[Value<'_>]) -> Vec<usize> {
    let mut max_len = alloc::vec![0_usize; schema.arrays.len()];
    for row in rows {
        let Value::Object(members) = row else {
            continue;
        };
        for (key, value) in members {
            if let Value::Array(arr) = value
                && let Some(Key::Array(index, _)) = row_key(schema, key)
                && let Some(slot) = max_len.get_mut(index)
            {
                *slot = (*slot).max(arr.len());
            }
        }
    }
    max_len
}

fn register_array_columns(
    arr_idx: usize,
    arr: crate::json::schema::ArrayMeta,
    len: usize,
    at: &Path,
    cx: &mut ReadCx,
    seen_ids: &mut BTreeSet<(usize, u32)>,
    out: &mut InferCols<'_>,
) {
    let ids: &[u32] = cx.ids.get(arr.element).map_or(&[], Vec::as_slice);
    for pos in 0..len {
        let fallback = u32_of(pos + 1);
        let id = ids.get(pos).copied().unwrap_or(fallback);
        if seen_ids.insert((arr_idx, id)) {
            out.header.push(HeaderToken::Array(
                arr_idx,
                NonZeroU32::new(id).unwrap_or(NonZeroU32::MIN),
            ));
            out.kinds.push(ColKind::Array {
                array_idx: arr_idx,
                json_key: arr.json,
                pos,
            });
        } else {
            cx.findings.push(Finding::new(
                Code::DuplicateColumn,
                Location::Json(at.clone()),
                Detail::None,
            ));
            out.header.push(HeaderToken::Unknown(Raw::owned(format!(
                "{}[{id}]",
                arr.json
            ))));
            out.kinds.push(ColKind::DupArray {
                array_idx: arr_idx,
                json_key: arr.json,
                pos,
            });
        }
    }
}

fn register_opt_columns<'a>(
    opts: &[Value<'a>],
    at: &Path,
    cx: &mut ReadCx,
    seen_opts: &mut BTreeSet<Cow<'a, str>>,
    out: &mut InferCols<'a>,
) {
    for opt_node in opts {
        let Some(ident) = super::rows::opt_name_cow(opt_node) else {
            continue;
        };
        if ident.contains(['\t', '\n', '\r']) || seen_opts.contains(ident.as_ref()) {
            continue;
        }
        let cloned = match ident {
            Cow::Borrowed(s) => Cow::Borrowed(*s),
            Cow::Owned(s) => Cow::Owned(s.clone()),
        };
        seen_opts.insert(cloned.clone());
        let parsed = match ident {
            Cow::Borrowed(s) => parse_opt_rest(s),
            Cow::Owned(s) => parse_opt_rest(s).map(IntoOwned::into_owned),
        };
        if let Some(opt) = parsed {
            out.header.push(HeaderToken::Opt(opt));
            out.kinds.push(ColKind::Opt(cloned));
        } else {
            cx.report(Code::UnknownColumn, at, Detail::None);
            out.header
                .push(HeaderToken::Unknown(Raw::owned(format!("opt_{ident}"))));
            out.kinds.push(ColKind::InvalidOpt(cloned));
        }
    }
}

fn infer_columns<'a>(
    schema: &RowSchema,
    rows: &[Value<'a>],
    at: &Path,
    cx: &mut ReadCx,
    out: &mut InferCols<'a>,
) {
    let max_len = max_array_lengths(schema, rows);
    let mut seen_stable = 0_u32;
    let mut seen_arrays = 0_u8;
    let mut seen_ids = BTreeSet::new();
    let mut seen_opts = BTreeSet::new();
    for row in rows {
        let Value::Object(members) = row else {
            continue;
        };
        for (key, value) in members {
            match row_key(schema, key) {
                Some(Key::Stable(idx)) => {
                    let bit = 1_u32 << u32_of(idx);
                    if seen_stable & bit == 0 {
                        seen_stable |= bit;
                        let json_key = schema.stable_keys.get(idx).copied().unwrap_or("");
                        out.header.push(HeaderToken::Stable(idx));
                        out.kinds.push(ColKind::Stable(idx, json_key));
                    }
                }
                Some(Key::Array(arr_idx, arr)) => {
                    let bit = 1_u8 << u8::try_from(arr_idx).unwrap_or(0);
                    if matches!(value, Value::Array(_)) && seen_arrays & bit == 0 {
                        seen_arrays |= bit;
                        let len = max_len.get(arr_idx).copied().unwrap_or(0);
                        register_array_columns(arr_idx, arr, len, at, cx, &mut seen_ids, out);
                    }
                }
                Some(Key::Opt) => {
                    if let Value::Array(opts) = value {
                        register_opt_columns(opts, at, cx, &mut seen_opts, out);
                    }
                }
                Some(Key::Ignored) | None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::{ColKind, count_slots};

    #[test]
    fn count_slots_totals_and_flags() {
        assert_eq!(
            count_slots(&[ColKind::Stable(0, "sml_id")]),
            (0, 0, 0, false)
        );
        let kinds = [
            ColKind::Array {
                array_idx: 0,
                json_key: "a",
                pos: 1,
            },
            ColKind::Array {
                array_idx: 0,
                json_key: "a",
                pos: 2,
            },
            ColKind::Opt(alloc::borrow::Cow::Borrowed("x")),
            ColKind::Opt(alloc::borrow::Cow::Borrowed("y")),
            ColKind::InvalidOpt(alloc::borrow::Cow::Borrowed("bad1")),
            ColKind::InvalidOpt(alloc::borrow::Cow::Borrowed("bad2")),
            ColKind::DupArray {
                array_idx: 0,
                json_key: "a",
                pos: 1,
            },
            ColKind::DupArray {
                array_idx: 0,
                json_key: "a",
                pos: 2,
            },
        ];
        assert_eq!(count_slots(&kinds), (2, 2, 4, true));
    }
}
