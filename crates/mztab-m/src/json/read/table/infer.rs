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
use crate::json::lexer::{RawTableScan, ScanOrder};
use crate::json::read::ReadCx;
use crate::json::schema::ArrayMeta;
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
    pub(super) slice: &'a str,
    pub(super) row_count: usize,
    pub(super) kinds: Vec<ColKind<'a>>,
    pub(super) numbers: usize,
    pub(super) opt: usize,
    pub(super) unknown: usize,
    pub(super) has_opt_field: bool,
}

pub(super) fn prepare_table<'a>(
    row_schema: &RowSchema,
    scan: RawTableScan<'a>,
    at: &Path,
    cx: &mut ReadCx,
) -> Option<PreparedTable<'a>> {
    if scan.row_count == 0 {
        return Some(PreparedTable {
            header: Vec::new(),
            slice: scan.slice,
            row_count: 0,
            kinds: Vec::new(),
            numbers: 0,
            opt: 0,
            unknown: 0,
            has_opt_field: false,
        });
    }
    if !scan.has_object {
        for idx in 0..scan.row_count {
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
    let mut seen_ids = BTreeSet::new();
    let mut opt_idents = scan.opt_idents.into_iter().map(Some).collect::<Vec<_>>();
    for item in scan.order {
        match item {
            ScanOrder::Field(idx) => {
                if let Some(field) = scan.fields.get(idx)
                    && let Some(Key::Stable(s_idx)) = row_key(row_schema, field.key.as_ref())
                {
                    let json_key = row_schema.stable_keys.get(s_idx).copied().unwrap_or("");
                    out.header.push(HeaderToken::Stable(s_idx));
                    out.kinds.push(ColKind::Stable(s_idx, json_key));
                }
            }
            ScanOrder::Array(idx) => {
                if let Some(field) = scan.fields.get(idx)
                    && let Some(Key::Array(arr_idx, arr)) = row_key(row_schema, field.key.as_ref())
                {
                    register_array_columns(
                        arr_idx,
                        arr,
                        field.max_len.unwrap_or(0),
                        at,
                        cx,
                        &mut seen_ids,
                        &mut out,
                    );
                }
            }
            ScanOrder::Opt(idx) => {
                opt_idents
                    .get_mut(idx)
                    .and_then(Option::take)
                    .into_iter()
                    .for_each(|ident| register_opt_column(ident, at, cx, &mut out));
            }
        }
    }
    let (numbers, opt, unknown, has_opt_field) = count_slots(&out.kinds);
    Some(PreparedTable {
        header: out.header,
        slice: scan.slice,
        row_count: scan.row_count,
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

fn register_array_columns(
    arr_idx: usize,
    arr: ArrayMeta,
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

fn register_opt_column<'a>(
    ident: Cow<'a, str>,
    at: &Path,
    cx: &mut ReadCx,
    out: &mut InferCols<'a>,
) {
    let parsed = match &ident {
        Cow::Borrowed(s) => parse_opt_rest(s),
        Cow::Owned(s) => parse_opt_rest(s).map(IntoOwned::into_owned),
    };
    if let Some(opt) = parsed {
        out.header.push(HeaderToken::Opt(opt));
        out.kinds.push(ColKind::Opt(ident));
    } else {
        cx.report(Code::UnknownColumn, at, Detail::None);
        out.header
            .push(HeaderToken::Unknown(Raw::owned(format!("opt_{ident}"))));
        out.kinds.push(ColKind::InvalidOpt(ident));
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
