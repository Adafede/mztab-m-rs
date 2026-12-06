//! Direct JSON table cell decoders (`Text`, `Decimal`, `Param`, integer, list, and `SpectraRef`).

use alloc::borrow::{Cow, ToOwned as _};
use alloc::format;
use alloc::string::ToString as _;
use alloc::vec::Vec;
use core::str::FromStr;

use super::number::{parse_positive_int, plain, plain_int};
use super::param::read_param;
use super::{
    LazyPath, has_bad_tsv_chars, push_shape, push_text, reanchor_findings,
    single_item_is_unwritable, type_into, unknown_keys,
};
use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding};
use crate::diag::location::Location;
use crate::id::MsRunId;
use crate::json::value::{Node, Value};
use crate::model::List;
use crate::model::colunit::SpectraRef;
use crate::owned::IntoOwned as _;
use crate::param::Param;
use crate::tsv::typing::{self, RawCell};
use crate::value::NULL;
use crate::value::cell::Cell;
use crate::value::decimal::Decimal;
use crate::value::text::{PartText, Raw, Text};
use crate::vocab::field::AmbiguityCode;

/// Signals a table cell carrying unrepresentable TSV line characters (`\t`, `\n`, trailing `\r`).
pub(super) struct CellBad;

fn check_row_string(s: &str, is_last: bool) -> Result<&str, CellBad> {
    if has_bad_tsv_chars(s, is_last) {
        Err(CellBad)
    } else {
        Ok(s)
    }
}

pub(super) fn cell_text(
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'static, Text<'static>>, CellBad> {
    let Some(node) = node else {
        return Ok(Cell::Null);
    };
    match &node.value {
        Value::Null => Ok(Cell::Null),
        Value::String(s) => {
            let s = check_row_string(s, is_last)?;
            Ok(type_into(s, at, findings, typing::text))
        }
        _ => {
            push_shape(findings, at, "a string");
            Ok(Cell::Null)
        }
    }
}

pub(super) fn cell_raw_text(
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Raw<'static>, CellBad> {
    let Some(node) = node else {
        return Ok(Raw::new(NULL));
    };
    match &node.value {
        Value::Null => Ok(Raw::new(NULL)),
        Value::String(s) => Ok(Raw::owned(check_row_string(s, is_last)?.to_string())),
        Value::Number(n) => Ok(Raw::owned(plain(n).into_owned())),
        _ => {
            push_shape(findings, at, "a string");
            Ok(Raw::new(NULL))
        }
    }
}

pub(super) fn cell_decimal(
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'static, Decimal<'static>>, CellBad> {
    let Some(node) = node else {
        return Ok(Cell::Null);
    };
    match &node.value {
        Value::Null => Ok(Cell::Null),
        Value::String(s) => {
            let s = check_row_string(s, is_last)?;
            Ok(type_into(s, at, findings, typing::decimal))
        }
        Value::Number(n) => Ok(type_into(&plain(n), at, findings, typing::decimal)),
        _ => {
            push_shape(findings, at, "a number");
            Ok(Cell::Null)
        }
    }
}

pub(super) fn cell_param(
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'static, Param<'static>>, CellBad> {
    let Some(node) = node else {
        return Ok(Cell::Null);
    };
    match &node.value {
        Value::Null => Ok(Cell::Null),
        Value::String(s) => {
            let s = check_row_string(s, is_last)?;
            Ok(type_into(s, at, findings, typing::param))
        }
        Value::Object(_) => Ok(read_param(node, at, findings).map_or(Cell::Null, Cell::Value)),
        _ => {
            push_shape(findings, at, "a parameter");
            Ok(Cell::Null)
        }
    }
}

pub(super) fn cell_ambiguity(
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'static, AmbiguityCode>, CellBad> {
    let Some(node) = node else {
        return Ok(Cell::Null);
    };
    match &node.value {
        Value::Null => Ok(Cell::Null),
        Value::String(s) => {
            let s = check_row_string(s, is_last)?;
            Ok(type_into(s, at, findings, typing::ambiguity))
        }
        Value::Number(n) => {
            let s = plain_int(n).map_or_else(|| plain(n), Cow::Owned);
            Ok(type_into(&s, at, findings, typing::ambiguity))
        }
        _ => {
            push_shape(findings, at, "an integer");
            Ok(Cell::Null)
        }
    }
}

pub(super) fn cell_int<T: FromStr + crate::owned::IntoOwned<Owned = T> + 'static>(
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'static, T>, CellBad> {
    let Some(node) = node else {
        return Ok(Cell::Null);
    };
    match &node.value {
        Value::Null => Ok(Cell::Null),
        Value::String(s) => {
            let s = check_row_string(s, is_last)?;
            Ok(type_into(s, at, findings, typing::integer::<T>))
        }
        Value::Number(n) => Ok(cell_int_number::<T>(n, at, findings)),
        _ => {
            push_shape(findings, at, "an integer");
            Ok(Cell::Null)
        }
    }
}

fn cell_int_number<T: FromStr + crate::owned::IntoOwned<Owned = T> + 'static>(
    n: &str,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Cell<'static, T> {
    let raw = if n.contains(['.', 'e', 'E']) {
        plain_int(n).map_or_else(|| plain(n), Cow::Owned)
    } else {
        Cow::Borrowed(n)
    };
    raw.parse::<T>().map_or_else(
        |_| type_into(&raw, at, findings, typing::integer::<T>),
        Cell::Value,
    )
}

enum RowListKind<'n> {
    Null,
    Tsv(&'n str),
    Array,
}

type RowListVisit<'v, 'n, 'a> =
    &'v mut dyn FnMut(&'n Node<'a>, bool, LazyPath<'_>, &mut Vec<Finding>) -> bool;

fn prepare_row_list<'n, 'a>(
    node: Option<&'n Node<'a>>,
    is_last: bool,
    expected: &'static str,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
    visit: RowListVisit<'_, 'n, 'a>,
) -> Result<RowListKind<'n>, CellBad> {
    let Some(node) = node else {
        return Ok(RowListKind::Null);
    };
    match &node.value {
        Value::Null => Ok(RowListKind::Null),
        Value::String(s) => Ok(RowListKind::Tsv(check_row_string(s, is_last)?)),
        Value::Array(items) => {
            if items.is_empty() {
                return Ok(RowListKind::Null);
            }
            let base = at.to_path();
            let single = items.len() == 1;
            let last = items.len() - 1;
            let mut aborted = false;
            for (idx, item) in items.iter().enumerate() {
                let item_path = base.clone().index(u32::try_from(idx).unwrap_or(u32::MAX));
                let item_at = LazyPath::Exact(&item_path);
                if let Value::String(s) = &item.value
                    && has_bad_tsv_chars(s, is_last && idx == last)
                {
                    return Err(CellBad);
                }
                if single && single_item_is_unwritable(item) {
                    push_text(findings, item_at);
                    aborted = true;
                    continue;
                }
                if let Value::String(s) = &item.value
                    && s.contains('|')
                {
                    push_text(findings, item_at);
                    aborted = true;
                    continue;
                }
                if !visit(item, is_last && idx == last, item_at, findings) {
                    aborted = true;
                }
            }
            Ok(if aborted {
                RowListKind::Null
            } else {
                RowListKind::Array
            })
        }
        _ => {
            push_shape(findings, at, expected);
            Ok(RowListKind::Null)
        }
    }
}

fn read_row_list<'n, 'a, T: crate::owned::IntoOwned<Owned = T> + 'static>(
    node: Option<&'n Node<'a>>,
    is_last: bool,
    expected: &'static str,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
    mut decode_item: impl FnMut(
        &'n Node<'a>,
        bool,
        LazyPath<'_>,
        &mut Vec<Finding>,
    ) -> Option<Cell<'static, T>>,
    parse_tsv_item: impl Fn(&mut typing::Cx<'_>, RawCell<'_>) -> Cell<'static, T>,
) -> Result<Cell<'static, List<'static, T>>, CellBad> {
    let mut out = Vec::new();
    match prepare_row_list(
        node,
        is_last,
        expected,
        at,
        findings,
        &mut |item, item_last, item_at, f| {
            decode_item(item, item_last, item_at, f).is_some_and(|cell| {
                out.push(cell);
                true
            })
        },
    )? {
        RowListKind::Null => Ok(Cell::Null),
        RowListKind::Array => Ok(Cell::Value(out)),
        RowListKind::Tsv(s) => {
            let mut raw_findings = Vec::new();
            let mut cx = typing::Cx {
                line: s,
                number: 1,
                findings: &mut raw_findings,
            };
            let val = typing::list(
                &mut cx,
                RawCell {
                    text: s,
                    number: 1,
                    offset: 0,
                },
                false,
                |tcx, cell| parse_tsv_item(tcx, cell),
            )
            .into_owned();
            reanchor_findings(at, raw_findings, findings);
            Ok(val)
        }
    }
}

pub(super) fn cell_list_text(
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'static, List<'static, Text<'static>>>, CellBad> {
    read_row_list(
        node,
        is_last,
        "an array of strings",
        at,
        findings,
        |item, _item_last, item_at, f| match &item.value {
            Value::Null => Some(Cell::Null),
            Value::String(s) => Some(type_into(s, item_at, f, typing::text)),
            _ => {
                push_shape(f, item_at, "a string");
                None
            }
        },
        |cx, raw| typing::text(cx, raw).into_owned(),
    )
}

pub(super) fn cell_list_decimal(
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'static, List<'static, Decimal<'static>>>, CellBad> {
    read_row_list(
        node,
        is_last,
        "an array of numbers",
        at,
        findings,
        |item, _item_last, item_at, f| match &item.value {
            Value::Null => Some(Cell::Null),
            Value::String(s) => Some(type_into(s, item_at, f, typing::decimal)),
            Value::Number(n) => Some(type_into(&plain(n), item_at, f, typing::decimal)),
            _ => {
                push_shape(f, item_at, "a number");
                None
            }
        },
        |cx, raw| typing::decimal(cx, raw).into_owned(),
    )
}

pub(super) fn cell_list_int(
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'static, List<'static, u32>>, CellBad> {
    read_row_list(
        node,
        is_last,
        "an array of integers",
        at,
        findings,
        |item, _item_last, item_at, f| match &item.value {
            Value::Null => Some(Cell::Null),
            Value::String(s) => Some(type_into(s, item_at, f, typing::integer::<u32>)),
            Value::Number(n) => Some(cell_int_number::<u32>(n, item_at, f)),
            _ => {
                push_shape(f, item_at, "an integer");
                None
            }
        },
        |cx, raw| typing::integer::<u32>(cx, raw).into_owned(),
    )
}

pub(super) fn cell_list_ids<I>(
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
    wrap: fn(u32) -> I,
) -> Result<Cell<'static, List<'static, I>>, CellBad> {
    Ok(cell_list_int(node, is_last, at, findings)?
        .map(|list| list.into_iter().map(|c| c.map(wrap)).collect()))
}

pub(super) fn cell_spectra_refs(
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'static, List<'static, SpectraRef<'static>>>, CellBad> {
    let Some(node) = node else {
        return Ok(Cell::Null);
    };
    if let Value::Array(items) = &node.value {
        // Reject unrepresentable control chars before decoding to match row-level CellBad ordering.
        let last = items.len().saturating_sub(1);
        for (idx, item) in items.iter().enumerate() {
            if let Some(Value::String(s)) = item.get("reference").map(|n| &n.value)
                && has_bad_tsv_chars(s, is_last && idx == last)
            {
                return Err(CellBad);
            }
        }
    }
    read_row_list(
        Some(node),
        is_last,
        "an array of spectra references",
        at,
        findings,
        |item, item_last, item_at, f| decode_spectra_ref_item(item, item_last, item_at, f),
        |cx, raw| typing::spectra_ref(cx, raw).into_owned(),
    )
}

fn decode_spectra_ref_item(
    item: &Node<'_>,
    _item_last: bool,
    item_at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Option<Cell<'static, SpectraRef<'static>>> {
    enum Sr<'a> {
        Null,
        Text(&'a str),
        Obj {
            run: &'a str,
            reference: Option<&'a str>,
        },
        BadObj,
        BadPipe,
    }
    if let Value::Object(members) = &item.value {
        let path = item_at.to_path();
        unknown_keys(members, &["ms_run", "reference"], &path, findings);
    }
    let sr = match &item.value {
        Value::Null => Sr::Null,
        Value::String(s) => Sr::Text(s.as_ref()),
        _ => match (
            item.get("ms_run").map(|n| &n.value),
            item.get("reference").map(|n| &n.value),
        ) {
            (Some(Value::Number(run)), Some(Value::String(reference))) => {
                if reference.contains('|') {
                    Sr::BadPipe
                } else {
                    Sr::Obj {
                        run,
                        reference: Some(reference.as_ref()),
                    }
                }
            }
            (Some(Value::Number(run)), Some(Value::Null) | None) => Sr::Obj {
                run,
                reference: None,
            },
            _ => Sr::BadObj,
        },
    };
    match sr {
        Sr::Null => Some(Cell::Null),
        Sr::Text(s) => Some(type_into(s, item_at, findings, typing::spectra_ref)),
        Sr::Obj { run, reference } => {
            Some(decode_spectra_ref_obj(run, reference, item_at, findings))
        }
        Sr::BadPipe => {
            push_text(findings, item_at);
            None
        }
        Sr::BadObj => {
            push_shape(findings, item_at, "a spectra reference");
            None
        }
    }
}

fn decode_spectra_ref_obj(
    run: &str,
    reference: Option<&str>,
    item_at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Cell<'static, SpectraRef<'static>> {
    if let Some(id) = parse_positive_int(run).map(MsRunId::from) {
        return reference.map_or_else(
            || {
                Cell::Value(SpectraRef {
                    ms_run: id,
                    reference: None,
                })
            },
            |r| {
                let trimmed = r.trim_end_matches(' ');
                if trimmed.len() != r.len() {
                    findings.push(Finding::new(
                        Code::CellWhitespace,
                        Location::Json(item_at.to_path()),
                        Detail::None,
                    ));
                }
                match PartText::owned(trimmed.to_owned()) {
                    Ok(t) => Cell::Value(SpectraRef {
                        ms_run: id,
                        reference: Some(t),
                    }),
                    Err(err) => {
                        findings.push(Finding::new(
                            Code::TextCell,
                            Location::Json(item_at.to_path()),
                            Detail::Text(err),
                        ));
                        Cell::Invalid(Raw::owned(format!("ms_run[{}]:{r}", id.get())))
                    }
                }
            },
        );
    }
    let run_str = plain_int(run).unwrap_or_else(|| run.to_string());
    let formatted = reference.map_or_else(
        || format!("ms_run[{run_str}]"),
        |r| format!("ms_run[{run_str}]:{r}"),
    );
    type_into(&formatted, item_at, findings, typing::spectra_ref)
}
