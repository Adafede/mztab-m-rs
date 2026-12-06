//! Schema-driven column inference for JSON table arrays.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::vec::Vec;
use core::num::NonZeroU32;

use super::{ColKind, Key, RowSchema, row_key};
use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding};
use crate::diag::location::{Location, Path};
use crate::json::read::{ReadCx, items};
use crate::json::value::{Node, Value};
use crate::model::table::OptColumn;
use crate::owned::IntoOwned as _;
use crate::tsv::table::{parse_opt_rest, u32_of};
use crate::value::text::Raw;

pub(super) enum HeaderToken {
    Stable(usize),
    Array(usize, NonZeroU32),
    Opt(OptColumn<'static>),
    Unknown(Raw<'static>),
}

pub(super) struct PreparedTable<'a> {
    pub(super) header: Vec<HeaderToken>,
    pub(super) rows: Vec<(u32, &'a Node<'a>, Path)>,
    pub(super) kinds: Vec<ColKind<'a>>,
    pub(super) stable_indices: Vec<usize>,
    pub(super) numbers: usize,
    pub(super) opt: usize,
    pub(super) unknown: usize,
    pub(super) has_opt_field: bool,
}

pub(super) fn prepare_table<'a>(
    row_schema: &RowSchema,
    node: &'a Node<'a>,
    at: &Path,
    cx: &mut ReadCx,
) -> Option<PreparedTable<'a>> {
    if !matches!(node.value, Value::Array(_)) {
        cx.report(Code::JsonShape, at, Detail::Expected("an array"));
        return None;
    }
    let rows = items(node, at, cx);
    if rows.is_empty() {
        return Some(PreparedTable {
            header: Vec::new(),
            rows,
            kinds: Vec::new(),
            stable_indices: Vec::new(),
            numbers: 0,
            opt: 0,
            unknown: 0,
            has_opt_field: false,
        });
    }
    if !rows
        .iter()
        .any(|(_, row, _)| matches!(row.value, Value::Object(_)))
    {
        for (_, _, here) in &rows {
            cx.report(Code::JsonShape, here, Detail::Expected("an object"));
        }
        return None;
    }

    let mut header = Vec::new();
    let mut kinds = Vec::new();
    let mut stable_indices = Vec::new();
    infer_columns(
        row_schema,
        &rows,
        at,
        cx,
        &mut header,
        &mut kinds,
        &mut stable_indices,
    );
    let (numbers, opt, unknown, has_opt_field) = count_slots(&kinds);
    Some(PreparedTable {
        header,
        rows,
        kinds,
        stable_indices,
        numbers,
        opt,
        unknown,
        has_opt_field,
    })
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

fn infer_columns<'a>(
    schema: &RowSchema,
    rows: &[(u32, &'a Node<'a>, Path)],
    at: &Path,
    cx: &mut ReadCx,
    header_cols: &mut Vec<HeaderToken>,
    kinds: &mut Vec<ColKind<'a>>,
    stable_indices: &mut Vec<usize>,
) {
    let mut max_len = alloc::vec![0_usize; schema.arrays.len()];
    for (_, row, _) in rows {
        let Value::Object(members) = &row.value else {
            continue;
        };
        for (key, value) in members {
            if let Some(Key::Array(index, _)) = row_key(schema, key)
                && let Value::Array(arr) = &value.value
                && let Some(slot) = max_len.get_mut(index)
            {
                *slot = (*slot).max(arr.len());
            }
        }
    }

    let mut seen = BTreeSet::new();
    let mut seen_ids = BTreeSet::new();
    let mut seen_opts = BTreeSet::new();
    for (_, row, _) in rows {
        let Value::Object(members) = &row.value else {
            continue;
        };
        for (key, value) in members {
            match row_key(schema, key) {
                Some(Key::Stable(idx, json_key)) => {
                    if seen.insert(key.as_ref()) {
                        header_cols.push(HeaderToken::Stable(idx));
                        kinds.push(ColKind::Stable(json_key));
                        stable_indices.push(idx);
                    }
                }
                Some(Key::Array(arr_idx, arr)) => {
                    if matches!(value.value, Value::Array(_)) && seen.insert(key.as_ref()) {
                        let len = max_len.get(arr_idx).copied().unwrap_or(0);
                        let ids: &[u32] = cx.ids.get(arr.element).map_or(&[], Vec::as_slice);
                        for pos in 0..len {
                            let fallback = u32_of(pos + 1);
                            let id = ids.get(pos).copied().unwrap_or(fallback);
                            if seen_ids.insert((arr_idx, id)) {
                                header_cols.push(HeaderToken::Array(
                                    arr_idx,
                                    NonZeroU32::new(id).unwrap_or(NonZeroU32::MIN),
                                ));
                                kinds.push(ColKind::Array {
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
                                header_cols.push(HeaderToken::Unknown(Raw::owned(format!(
                                    "{}[{id}]",
                                    arr.json
                                ))));
                                kinds.push(ColKind::DupArray {
                                    array_idx: arr_idx,
                                    json_key: arr.json,
                                    pos,
                                });
                            }
                        }
                    }
                }
                Some(Key::Opt) => {
                    let Value::Array(opts) = &value.value else {
                        continue;
                    };
                    for opt_node in opts {
                        if let Some(ident) = super::rows::opt_name(opt_node)
                            && !ident.contains(['\t', '\n', '\r'])
                            && seen_opts.insert(ident)
                        {
                            if let Some(opt) = parse_opt_rest(ident) {
                                header_cols.push(HeaderToken::Opt(opt.into_owned()));
                                kinds.push(ColKind::Opt(ident));
                            } else {
                                cx.report(Code::UnknownColumn, at, Detail::None);
                                header_cols
                                    .push(HeaderToken::Unknown(Raw::owned(format!("opt_{ident}"))));
                                kinds.push(ColKind::InvalidOpt(ident));
                            }
                        }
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
        assert_eq!(count_slots(&[ColKind::Stable("sml_id")]), (0, 0, 0, false));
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
            ColKind::Opt("x"),
            ColKind::Opt("y"),
            ColKind::InvalidOpt("bad1"),
            ColKind::InvalidOpt("bad2"),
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
