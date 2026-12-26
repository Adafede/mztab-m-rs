//! Direct JSON table cell decoders (`Text`, `Decimal`, `Param`, integer, list, and `SpectraRef`).

use alloc::borrow::{Cow, ToOwned as _};
use alloc::format;
use alloc::string::ToString as _;
use alloc::vec::Vec;
use core::str::FromStr;

use super::number::{parse_positive_int, plain, plain_int, plain_int_of};
use super::param::read_param;
use super::{
    LazyPath, has_bad_tsv_chars, push_shape, push_text, single_item_is_unwritable, type_cow,
    type_cow_val, type_into, unknown_keys,
};
use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding};
use crate::diag::location::Location;
use crate::id::MsRunId;
use crate::json::value::Value;
use crate::model::List;
use crate::model::colunit::SpectraRef;
use crate::param::Param;
use crate::tsv::table::u32_of;
use crate::tsv::typing;
use crate::value::NULL;
use crate::value::cell::Cell;
use crate::value::decimal::Decimal;
use crate::value::text::{PartText, Raw, Text};
use crate::vocab::field::AmbiguityCode;

/// Signals a table cell carrying unrepresentable TSV line characters (`\t`, `\n`, trailing `\r`).
pub(super) struct CellBad;

fn check_row_cow<'n, 'a>(s: &'n Cow<'a, str>, is_last: bool) -> Result<&'n Cow<'a, str>, CellBad> {
    if has_bad_tsv_chars(s, is_last) {
        Err(CellBad)
    } else {
        Ok(s)
    }
}

fn raw_from_cow<'a>(cow: &Cow<'a, str>) -> Raw<'a> {
    match cow {
        Cow::Borrowed(s) => Raw::new(s),
        Cow::Owned(s) => Raw::owned(s.clone()),
    }
}

pub(super) fn cell_text<'a>(
    node: Option<&Value<'a>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'a, Text<'a>>, CellBad> {
    let Some(node) = node else {
        return Ok(Cell::Null);
    };
    match node {
        Value::Null => Ok(Cell::Null),
        Value::String(s) => {
            let s = check_row_cow(s, is_last)?;
            Ok(type_cow!(s, at, findings, typing::text))
        }
        _ => {
            push_shape(findings, at, "a string");
            Ok(Cell::Null)
        }
    }
}

pub(super) fn cell_raw_text<'a>(
    node: Option<&Value<'a>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Raw<'a>, CellBad> {
    let Some(node) = node else {
        return Ok(Raw::new(NULL));
    };
    match node {
        Value::Null => Ok(Raw::new(NULL)),
        Value::String(s) => Ok(raw_from_cow(check_row_cow(s, is_last)?)),
        Value::Number(n) => Ok(match plain(n) {
            Cow::Borrowed(s) => Raw::new(s),
            Cow::Owned(s) => Raw::owned(s),
        }),
        _ => {
            push_shape(findings, at, "a string");
            Ok(Raw::new(NULL))
        }
    }
}

pub(super) fn cell_decimal<'a>(
    node: Option<&Value<'a>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'a, Decimal<'a>>, CellBad> {
    let Some(node) = node else {
        return Ok(Cell::Null);
    };
    match node {
        Value::Null => Ok(Cell::Null),
        Value::String(s) => {
            let s = check_row_cow(s, is_last)?;
            Ok(type_cow!(s, at, findings, typing::decimal))
        }
        Value::Number(n) => Ok(type_cow_val!(plain(n), at, findings, typing::decimal)),
        _ => {
            push_shape(findings, at, "a number");
            Ok(Cell::Null)
        }
    }
}

pub(super) fn cell_param<'a>(
    node: Option<&Value<'a>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'a, Param<'a>>, CellBad> {
    let Some(node) = node else {
        return Ok(Cell::Null);
    };
    match node {
        Value::Null => Ok(Cell::Null),
        Value::String(s) => {
            let s = check_row_cow(s, is_last)?;
            Ok(type_cow!(s, at, findings, typing::param))
        }
        Value::Object(_) => Ok(read_param(node, at, findings).map_or(Cell::Null, Cell::Value)),
        _ => {
            push_shape(findings, at, "a parameter");
            Ok(Cell::Null)
        }
    }
}

pub(super) fn cell_ambiguity<'a>(
    node: Option<&Value<'a>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'a, AmbiguityCode>, CellBad> {
    let Some(node) = node else {
        return Ok(Cell::Null);
    };
    match node {
        Value::Null => Ok(Cell::Null),
        Value::String(s) => {
            let s = check_row_cow(s, is_last)?;
            Ok(type_cow!(s, at, findings, typing::ambiguity))
        }
        Value::Number(n) => {
            let expanded = plain(n);
            let s = plain_int_of(&expanded).map_or(expanded, Cow::Owned);
            Ok(type_cow_val!(s, at, findings, typing::ambiguity))
        }
        _ => {
            push_shape(findings, at, "an integer");
            Ok(Cell::Null)
        }
    }
}

pub(super) fn cell_int<'a, T: FromStr + crate::owned::IntoOwned<Owned = T> + 'static>(
    node: Option<&Value<'a>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'a, T>, CellBad> {
    let Some(node) = node else {
        return Ok(Cell::Null);
    };
    match node {
        Value::Null => Ok(Cell::Null),
        Value::String(s) => {
            let s = check_row_cow(s, is_last)?;
            Ok(type_cow!(s, at, findings, typing::integer::<T>))
        }
        Value::Number(n) => Ok(cell_int_number::<T>(n, at, findings)),
        _ => {
            push_shape(findings, at, "an integer");
            Ok(Cell::Null)
        }
    }
}

fn cell_int_number<'a, T: FromStr + crate::owned::IntoOwned<Owned = T> + 'static>(
    n: &'a str,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Cell<'a, T> {
    let raw = if n == "-0" {
        Cow::Borrowed("0")
    } else if n.contains(['.', 'e', 'E']) {
        let expanded = plain(n);
        plain_int_of(&expanded).map_or(expanded, Cow::Owned)
    } else {
        Cow::Borrowed(n)
    };
    raw.parse::<T>().map_or_else(
        |_| type_cow_val!(raw, at, findings, typing::integer::<T>),
        Cell::Value,
    )
}

enum RowListKind<'n, 'a> {
    Null,
    Tsv(&'n Cow<'a, str>),
    Array,
}

type RowListVisit<'v, 'n, 'a> =
    &'v mut dyn FnMut(&'n Value<'a>, LazyPath<'_>, &mut Vec<Finding>) -> bool;

fn prepare_row_list<'n, 'a>(
    node: Option<&'n Value<'a>>,
    is_last: bool,
    expected: &'static str,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
    visit: RowListVisit<'_, 'n, 'a>,
) -> Result<RowListKind<'n, 'a>, CellBad> {
    let Some(node) = node else {
        return Ok(RowListKind::Null);
    };
    match node {
        Value::Null => Ok(RowListKind::Null),
        Value::String(s) => Ok(RowListKind::Tsv(check_row_cow(s, is_last)?)),
        Value::Array(items) => {
            if items.is_empty() {
                return Ok(RowListKind::Null);
            }
            let single = items.len() == 1;
            let last = items.len() - 1;
            let mut aborted = false;
            for (idx, item) in items.iter().enumerate() {
                let item_at = at.list_item(u32_of(idx));
                if let Value::String(s) = item
                    && has_bad_tsv_chars(s, is_last && idx == last)
                {
                    return Err(CellBad);
                }
                if single && single_item_is_unwritable(item) {
                    push_text(findings, item_at);
                    aborted = true;
                    continue;
                }
                if let Value::String(s) = item
                    && s.contains('|')
                {
                    push_text(findings, item_at);
                    aborted = true;
                    continue;
                }
                if !visit(item, item_at, findings) {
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

pub(super) fn cell_list_text<'a>(
    node: Option<&Value<'a>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'a, List<'a, Text<'a>>>, CellBad> {
    let mut out = Vec::new();
    match prepare_row_list(
        node,
        is_last,
        "an array of strings",
        at,
        findings,
        &mut |item, item_at, f| match item {
            Value::Null => {
                out.push(Cell::Null);
                true
            }
            Value::String(s) => {
                out.push(type_cow!(s, item_at, f, typing::text));
                true
            }
            _ => {
                push_shape(f, item_at, "a string");
                false
            }
        },
    )? {
        RowListKind::Null => Ok(Cell::Null),
        RowListKind::Array => Ok(Cell::Value(out)),
        RowListKind::Tsv(cow) => Ok(type_cow!(cow, at, findings, |tcx, raw| {
            typing::list(tcx, raw, false, typing::text)
        })),
    }
}

pub(super) fn cell_list_decimal<'a>(
    node: Option<&Value<'a>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'a, List<'a, Decimal<'a>>>, CellBad> {
    let mut out = Vec::new();
    match prepare_row_list(
        node,
        is_last,
        "an array of numbers",
        at,
        findings,
        &mut |item, item_at, f| match item {
            Value::Null => {
                out.push(Cell::Null);
                true
            }
            Value::String(s) => {
                out.push(type_cow!(s, item_at, f, typing::decimal));
                true
            }
            Value::Number(n) => {
                out.push(type_cow_val!(plain(n), item_at, f, typing::decimal));
                true
            }
            _ => {
                push_shape(f, item_at, "a number");
                false
            }
        },
    )? {
        RowListKind::Null => Ok(Cell::Null),
        RowListKind::Array => Ok(Cell::Value(out)),
        RowListKind::Tsv(cow) => Ok(type_cow!(cow, at, findings, |tcx, raw| {
            typing::list(tcx, raw, false, typing::decimal)
        })),
    }
}

pub(super) fn cell_list_int<'a>(
    node: Option<&Value<'a>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'a, List<'a, u32>>, CellBad> {
    let mut out = Vec::new();
    match prepare_row_list(
        node,
        is_last,
        "an array of integers",
        at,
        findings,
        &mut |item, item_at, f| match item {
            Value::Null => {
                out.push(Cell::Null);
                true
            }
            Value::String(s) => {
                out.push(type_cow!(s, item_at, f, typing::integer::<u32>));
                true
            }
            Value::Number(n) => {
                out.push(cell_int_number::<u32>(n, item_at, f));
                true
            }
            _ => {
                push_shape(f, item_at, "an integer");
                false
            }
        },
    )? {
        RowListKind::Null => Ok(Cell::Null),
        RowListKind::Array => Ok(Cell::Value(out)),
        RowListKind::Tsv(cow) => Ok(type_cow!(cow, at, findings, |tcx, raw| {
            typing::list(tcx, raw, false, typing::integer::<u32>)
        })),
    }
}

pub(super) fn cell_list_ids<'a, I>(
    node: Option<&Value<'a>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
    wrap: fn(u32) -> I,
) -> Result<Cell<'a, List<'a, I>>, CellBad> {
    Ok(cell_list_int(node, is_last, at, findings)?
        .map(|list| list.into_iter().map(|c| c.map(wrap)).collect()))
}

pub(super) fn cell_spectra_refs<'a>(
    node: Option<&Value<'a>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'a, List<'a, SpectraRef<'a>>>, CellBad> {
    let Some(node) = node else {
        return Ok(Cell::Null);
    };
    if let Value::Array(items) = node {
        // Reject unrepresentable control chars before decoding to match row-level CellBad ordering.
        let last = items.len().saturating_sub(1);
        for (idx, item) in items.iter().enumerate() {
            if let Some(Value::String(s)) = item.get("reference")
                && has_bad_tsv_chars(s, is_last && idx == last)
            {
                return Err(CellBad);
            }
        }
    }
    let mut out = Vec::new();
    match prepare_row_list(
        Some(node),
        is_last,
        "an array of spectra references",
        at,
        findings,
        &mut |item, item_at, f| {
            decode_spectra_ref_item(item, item_at, f).is_some_and(|c| {
                out.push(c);
                true
            })
        },
    )? {
        RowListKind::Null => Ok(Cell::Null),
        RowListKind::Array => Ok(Cell::Value(out)),
        RowListKind::Tsv(cow) => Ok(type_cow!(cow, at, findings, |tcx, raw| {
            typing::list(tcx, raw, false, typing::spectra_ref)
        })),
    }
}

fn decode_spectra_ref_item<'a>(
    item: &Value<'a>,
    item_at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Option<Cell<'a, SpectraRef<'a>>> {
    match item {
        Value::Null => Some(Cell::Null),
        Value::String(s) => Some(type_cow!(s, item_at, findings, typing::spectra_ref)),
        Value::Object(members) => {
            unknown_keys(members, &["ms_run", "reference"], item_at, findings);
            let mut run = None;
            let mut reference = None;
            for (k, v) in members {
                match k.as_ref() {
                    "ms_run" if run.is_none() => run = Some(v),
                    "reference" if reference.is_none() => reference = Some(v),
                    _ => {}
                }
            }
            match (run, reference) {
                (Some(Value::Number(_)), Some(Value::String(r))) if r.contains('|') => {
                    push_text(findings, item_at);
                    None
                }
                (Some(Value::Number(run)), Some(Value::String(r))) => {
                    Some(decode_spectra_ref_obj(run, Some(r), item_at, findings))
                }
                (Some(Value::Number(run)), Some(Value::Null) | None) => {
                    Some(decode_spectra_ref_obj(run, None, item_at, findings))
                }
                _ => {
                    push_shape(findings, item_at, "a spectra reference");
                    None
                }
            }
        }
        _ => {
            push_shape(findings, item_at, "a spectra reference");
            None
        }
    }
}

fn decode_spectra_ref_obj<'a>(
    run: &'a str,
    reference: Option<&Cow<'a, str>>,
    item_at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Cell<'a, SpectraRef<'a>> {
    if let Some(id) = parse_positive_int(run).map(MsRunId::from) {
        return reference.map_or_else(
            || {
                Cell::Value(SpectraRef {
                    ms_run: id,
                    reference: None,
                })
            },
            |r_cow| {
                let r = r_cow.as_ref();
                let trimmed = r.trim_end_matches(' ');
                if trimmed.len() != r.len() {
                    findings.push(Finding::new(
                        Code::CellWhitespace,
                        Location::Json(item_at.to_path()),
                        Detail::None,
                    ));
                }
                let parsed_part = match r_cow {
                    Cow::Borrowed(s) => PartText::new(s.trim_end_matches(' ')),
                    Cow::Owned(_) => PartText::owned(trimmed.to_owned()),
                };
                match parsed_part {
                    Ok(t) if crate::model::colunit::has_edge_whitespace(t.as_str()) => {
                        findings.push(Finding::new(
                            Code::ValueSyntax,
                            Location::Json(item_at.to_path()),
                            Detail::Expected("`ms_run[n]` or `ms_run[n]:reference`"),
                        ));
                        Cell::Invalid(Raw::owned(format!("ms_run[{}]:{r}", id.get())))
                    }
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
        |r| format!("ms_run[{run_str}]:{}", r.as_ref()),
    );
    type_into(&formatted, item_at, findings, typing::spectra_ref)
}
