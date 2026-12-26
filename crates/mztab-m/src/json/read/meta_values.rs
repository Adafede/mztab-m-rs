//! Direct JSON decoding for metadata scalar, array, reference, publication, and colunit values.

use alloc::borrow::Cow;
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::fmt::Write as _;
use core::num::NonZeroU32;

use super::number::{parse_positive_int, plain_int};
use super::param::{read_extended_param, read_param};
use super::{
    LazyPath, ReadCx, has_bad_tsv_chars, items, push_shape, single_item_is_unwritable,
    type_borrowed, type_cow, type_into, unknown_keys,
};
use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding};
use crate::diag::location::Path;
use crate::id::{AssayId, ElementId, InstrumentId, MsRunId, ProtocolId, SampleId, StudyVariableId};
use crate::json::schema::{RefKind, RefsKind, Shape};
use crate::json::value::Value;
use crate::meta::key::{MtdKey, ValueKind};
use crate::model::List;
use crate::model::colunit::ColUnit;
use crate::model::meta_value::{InsertError, MtdValue};
use crate::model::metadata::Metadata;
use crate::param::ExtendedParam;
use crate::tsv::mtd::mtd_value;
use crate::tsv::splitter::Splitter;
use crate::tsv::typing;
use crate::value::NULL;
use crate::value::cell::Cell;
use crate::value::text::{Raw, Text};

/// Types a metadata string via the TSV metadata typer and inserts it into `meta`.
pub(super) fn insert_mtd_string(
    key: MtdKey,
    text: &str,
    at: &Path,
    meta: &mut Metadata<'_>,
    cx: &mut ReadCx,
) {
    if has_bad_tsv_chars(text, true) {
        cx.report(Code::JsonText, at, Detail::None);
        return;
    }
    let val = cx.type_cell(text, at, |tcx, raw| mtd_value(tcx, key.kind(), raw));
    insert_mtd(key, val, at, meta, cx);
}

fn insert_mtd_borrowed<'a>(
    key: MtdKey,
    text: &'a str,
    at: &Path,
    meta: &mut Metadata<'a>,
    cx: &mut ReadCx,
) {
    // Borrowed RFC 8259 strings are unescaped, so they cannot contain control bytes (`< 0x20`).
    let val = type_borrowed(text, LazyPath::Exact(at), &mut cx.findings, |tcx, raw| {
        mtd_value(tcx, key.kind(), raw)
    });
    insert_mtd(key, val, at, meta, cx);
}

/// Inserts a decoded metadata value, reporting duplicate keys at `at`.
pub(super) fn insert_mtd<'a>(
    key: MtdKey,
    val: MtdValue<'a>,
    at: &Path,
    meta: &mut Metadata<'a>,
    cx: &mut ReadCx,
) {
    if meta.insert(key, val) == Err(InsertError::Occupied) {
        cx.report(Code::DuplicateMtdKey, at, Detail::None);
    }
}

/// Decodes a JSON metadata value directly into `meta` at `key`.
pub(super) fn read_meta_field<'a>(
    node: &Value<'a>,
    shape: Shape,
    key: MtdKey,
    at: &Path,
    meta: &mut Metadata<'a>,
    cx: &mut ReadCx,
) {
    match (node, shape) {
        (Value::Null, _) => {}
        (Value::String(Cow::Borrowed(s)), _) => insert_mtd_borrowed(key, s, at, meta, cx),
        (Value::String(Cow::Owned(s)), _) => insert_mtd_string(key, s, at, meta, cx),
        (Value::Number(n), Shape::Ref(kind)) => {
            let val = match kind {
                RefKind::Instrument => parse_positive_int(n)
                    .map(InstrumentId::from)
                    .map(|i| MtdValue::InstrumentRef(Cell::Value(i))),
                RefKind::Sample => parse_positive_int(n)
                    .map(SampleId::from)
                    .map(|i| MtdValue::SampleRef(Cell::Value(i))),
            };
            if let Some(val) = val {
                insert_mtd(key, val, at, meta, cx);
            } else {
                let raw = plain_int(n).unwrap_or_else(|| (*n).to_string());
                insert_mtd_string(key, &format!("{}[{raw}]", kind.element()), at, meta, cx);
            }
        }
        (Value::Object(_), Shape::Param | Shape::Indexed) => {
            if let Some(p) = read_param(node, LazyPath::Exact(at), &mut cx.findings) {
                let val = match shape {
                    Shape::Param => MtdValue::Param(Cell::Value(p)),
                    _ => MtdValue::ParamList(Cell::Value(alloc::vec![Cell::Value(p)])),
                };
                insert_mtd(key, val, at, meta, cx);
            }
        }
        (Value::Object(_), Shape::TextOrParam) => {
            if let Some(p) = read_param(node, LazyPath::Exact(at), &mut cx.findings) {
                insert_mtd_string(key, &p.to_string(), at, meta, cx);
            }
        }
        (Value::Array(_), Shape::Params) => read_meta_params(node, key, at, meta, cx),
        (Value::Array(_), Shape::Refs(kind)) => {
            read_meta_refs(node, kind, key, at, meta, cx);
        }
        (Value::Array(_), Shape::Publication) => read_meta_publications(node, key, at, meta, cx),
        _ => cx.report(Code::JsonShape, at, Detail::Expected(expected_shape(shape))),
    }
}

const fn expected_shape(shape: Shape) -> &'static str {
    match shape {
        Shape::Text => "a string",
        Shape::TextOrParam => "a string or a parameter",
        Shape::Param | Shape::Indexed => "a parameter",
        Shape::Params => "an array of parameters",
        Shape::Ref(_) => "an integer",
        Shape::Refs(_) => "an array of integers",
        Shape::Publication => "an array of publication items",
    }
}

enum ParamItem<'n, 'a> {
    Null,
    Obj(ExtendedParam<'a>),
    Str(&'n Cow<'a, str>),
}

/// Reads the items of a parameter array. With `nesting`, the value of a
/// parameter object may be a parameter object.
fn collect_meta_params<'n, 'a>(
    raw_items: &[(u32, &'n Value<'a>, Path)],
    nesting: bool,
    cx: &mut ReadCx,
) -> Option<(Vec<ParamItem<'n, 'a>>, bool)> {
    let single = raw_items.len() == 1;
    let last = raw_items.len() - 1;
    let mut splitter = Splitter::new(true);
    let mut needs_tsv_join = false;
    let mut collected = Vec::with_capacity(raw_items.len());
    let mut aborted = false;
    for (idx, item, here) in raw_items {
        if single && single_item_is_unwritable(item) {
            cx.report(Code::JsonText, here, Detail::None);
            aborted = true;
            continue;
        }
        match item {
            Value::Null => collected.push(ParamItem::Null),
            Value::String(s) => {
                if has_bad_tsv_chars(s, usize::try_from(*idx).unwrap_or(usize::MAX) == last) {
                    cx.report(Code::JsonText, here, Detail::None);
                    return None;
                }
                if s.bytes().any(|b| splitter.step(b)) || !splitter.at_rest() {
                    needs_tsv_join = true;
                }
                collected.push(ParamItem::Str(s));
            }
            Value::Object(_) => {
                let at = LazyPath::Exact(here);
                let param = if nesting {
                    read_extended_param(item, at, &mut cx.findings)
                } else {
                    read_param(item, at, &mut cx.findings).map(ExtendedParam::from)
                };
                if let Some(p) = param {
                    collected.push(ParamItem::Obj(p));
                } else {
                    aborted = true;
                }
            }
            _ => {
                cx.report(Code::JsonShape, here, Detail::Expected("a parameter"));
                aborted = true;
            }
        }
    }
    (!aborted).then_some((collected, needs_tsv_join))
}

fn join_meta_params(collected: Vec<ParamItem<'_, '_>>) -> String {
    let mut joined = String::new();
    for (i, item) in collected.into_iter().enumerate() {
        if i > 0 {
            joined.push('|');
        }
        match item {
            ParamItem::Null => joined.push_str(NULL),
            ParamItem::Str(s) => joined.push_str(s.as_ref()),
            ParamItem::Obj(p) => {
                let _ = write!(joined, "{p}").ok();
            }
        }
    }
    joined
}

fn read_meta_params<'a>(
    node: &Value<'a>,
    key: MtdKey,
    at: &Path,
    meta: &mut Metadata<'a>,
    cx: &mut ReadCx,
) {
    let raw_items = items(node, at, cx);
    if raw_items.is_empty() {
        return;
    }
    let nesting = key.kind() == ValueKind::ExtendedParamList;
    let Some((collected, needs_tsv_join)) = collect_meta_params(&raw_items, nesting, cx) else {
        return;
    };
    if needs_tsv_join {
        let joined = join_meta_params(collected);
        let val = cx.type_cell(&joined, at, |tcx, raw| mtd_value(tcx, key.kind(), raw));
        insert_mtd(key, val, at, meta, cx);
        return;
    }
    let items = collected.into_iter().zip(&raw_items);
    let value = if nesting {
        let out = items
            .map(|(item, (_, _, here))| match item {
                ParamItem::Null => Cell::Null,
                ParamItem::Obj(p) => Cell::Value(p),
                ParamItem::Str(s) => type_cow!(
                    s,
                    LazyPath::Exact(here),
                    &mut cx.findings,
                    typing::extended_param
                ),
            })
            .collect();
        MtdValue::ExtendedParamList(Cell::Value(out))
    } else {
        let out = items
            .map(|(item, (_, _, here))| match item {
                ParamItem::Null => Cell::Null,
                ParamItem::Obj(p) => Cell::Value(p.into_parts().0),
                ParamItem::Str(s) => {
                    type_cow!(s, LazyPath::Exact(here), &mut cx.findings, typing::param)
                }
            })
            .collect();
        MtdValue::ParamList(Cell::Value(out))
    };
    insert_mtd(key, value, at, meta, cx);
}

enum RefItem<'n, 'a> {
    Null,
    Id(NonZeroU32),
    BadNum(String),
    Str(&'n Cow<'a, str>),
}

enum MetaScanItem {
    Ok,
    Pipe,
    Error,
}

fn scan_meta_array<'n, 'a>(
    raw_items: &[(u32, &'n Value<'a>, Path)],
    cx: &mut ReadCx,
    mut visit: impl FnMut(&'n Value<'a>, bool, &Path, &mut Vec<Finding>) -> MetaScanItem,
) -> bool {
    if raw_items.is_empty() {
        return false;
    }
    let single = raw_items.len() == 1;
    let last = raw_items.len() - 1;
    let mut bad_line_at: Option<Path> = None;
    let mut aborted = false;
    for (idx, item, here) in raw_items {
        let is_last = usize::try_from(*idx).unwrap_or(usize::MAX) == last;
        let bad_chars = if let Value::String(s) = item
            && has_bad_tsv_chars(s, is_last)
        {
            bad_line_at.get_or_insert_with(|| here.clone());
            true
        } else {
            false
        };
        if single && single_item_is_unwritable(item) {
            // Unwritable single items are `Null` or whitespace/`"null"`, never `\t`/`\n`/`\r`.
            cx.report(Code::JsonText, here, Detail::None);
            aborted = true;
            continue;
        }
        if let Value::String(s) = item
            && s.contains('|')
        {
            if !bad_chars {
                cx.report(Code::JsonText, here, Detail::None);
            }
            aborted = true;
            continue;
        }
        match visit(item, is_last, here, &mut cx.findings) {
            MetaScanItem::Ok => {}
            MetaScanItem::Pipe => {
                // Only `Value::Object` returns `Pipe`, and `bad_chars` is only set for `Value::String`.
                cx.report(Code::JsonText, here, Detail::None);
                aborted = true;
            }
            MetaScanItem::Error => aborted = true,
        }
    }
    if let Some(err_at) = bad_line_at {
        cx.report(Code::JsonText, &err_at, Detail::None);
        return false;
    }
    !aborted
}

fn read_meta_refs<'a>(
    node: &Value<'a>,
    kind: RefsKind,
    key: MtdKey,
    at: &Path,
    meta: &mut Metadata<'a>,
    cx: &mut ReadCx,
) {
    let element = kind.element();
    let raw_items = items(node, at, cx);
    let mut parsed = Vec::with_capacity(raw_items.len());
    if !scan_meta_array(&raw_items, cx, |item, _is_last, here, findings| {
        match item {
            Value::Null => parsed.push(RefItem::Null),
            Value::String(s) => parsed.push(RefItem::Str(s)),
            Value::Number(n) => parsed.push(parse_positive_int(n).map_or_else(
                || {
                    RefItem::BadNum(format!(
                        "{element}[{}]",
                        plain_int(n).unwrap_or_else(|| (*n).to_string())
                    ))
                },
                RefItem::Id,
            )),
            _ => {
                push_shape(findings, LazyPath::Exact(here), "an integer");
                return MetaScanItem::Error;
            }
        }
        MetaScanItem::Ok
    }) {
        return;
    }
    let val = match kind {
        RefsKind::MsRun => MtdValue::MsRunRefs(Cell::Value(build_ref_cells::<MsRunId>(
            &parsed,
            &raw_items,
            "`ms_run[n]`",
            &mut cx.findings,
        ))),
        RefsKind::Protocol => MtdValue::ProtocolRefs(Cell::Value(build_ref_cells::<ProtocolId>(
            &parsed,
            &raw_items,
            "`protocol[n]`",
            &mut cx.findings,
        ))),
        RefsKind::Assay => MtdValue::AssayRefs(Cell::Value(build_ref_cells::<AssayId>(
            &parsed,
            &raw_items,
            "`assay[n]`",
            &mut cx.findings,
        ))),
        RefsKind::StudyVariable => {
            MtdValue::StudyVariableRefs(Cell::Value(build_ref_cells::<StudyVariableId>(
                &parsed,
                &raw_items,
                "`study_variable[n]`",
                &mut cx.findings,
            )))
        }
    };
    insert_mtd(key, val, at, meta, cx);
}

fn build_ref_cells<'a, I: From<NonZeroU32> + ElementId + crate::owned::IntoOwned<Owned = I>>(
    parsed: &[RefItem<'_, 'a>],
    raw_items: &[(u32, &Value<'a>, Path)],
    expected: &'static str,
    findings: &mut Vec<Finding>,
) -> List<'a, I> {
    let mut out = Vec::with_capacity(parsed.len());
    for (item, (_, _, here)) in parsed.iter().zip(raw_items) {
        let cell = match item {
            RefItem::Null => Cell::Null,
            RefItem::Id(id) => Cell::Value(I::from(*id)),
            RefItem::BadNum(s) => type_into(s, LazyPath::Exact(here), findings, |tcx, raw| {
                typing::reference::<I>(tcx, raw, expected)
            }),
            RefItem::Str(s) => type_cow!(*s, LazyPath::Exact(here), findings, |tcx, raw| {
                typing::reference::<I>(tcx, raw, expected)
            }),
        };
        out.push(cell);
    }
    out
}

fn read_meta_publications<'a>(
    node: &Value<'a>,
    key: MtdKey,
    at: &Path,
    meta: &mut Metadata<'a>,
    cx: &mut ReadCx,
) {
    enum PubRaw<'n, 'a> {
        Null,
        Str(&'n Cow<'a, str>),
        Pair(&'n str, &'n str),
    }
    let raw_items = items(node, at, cx);
    let mut parsed = Vec::with_capacity(raw_items.len());
    if !scan_meta_array(&raw_items, cx, |item, is_last, here, findings| {
        match item {
            Value::Null => parsed.push(PubRaw::Null),
            Value::String(s) => parsed.push(PubRaw::Str(s)),
            Value::Object(members) => {
                unknown_keys(
                    members,
                    &["type", "accession"],
                    LazyPath::Exact(here),
                    findings,
                );
                let field = |k: &str| match item.get(k) {
                    Some(Value::String(s)) => Some(s.as_ref()),
                    _ => None,
                };
                match (field("type"), field("accession")) {
                    (Some(kind), Some(acc))
                        if kind.contains('|')
                            || acc.contains('|')
                            || has_bad_tsv_chars(kind, false)
                            || has_bad_tsv_chars(acc, is_last) =>
                    {
                        return MetaScanItem::Pipe;
                    }
                    (Some(kind), Some(acc)) => parsed.push(PubRaw::Pair(kind, acc)),
                    _ => {
                        push_shape(findings, LazyPath::Exact(here), "a publication item");
                        return MetaScanItem::Error;
                    }
                }
            }
            _ => {
                push_shape(findings, LazyPath::Exact(here), "a publication item");
                return MetaScanItem::Error;
            }
        }
        MetaScanItem::Ok
    }) {
        return;
    }
    let list = parsed
        .into_iter()
        .zip(&raw_items)
        .map(|(item, (_, _, here))| match item {
            PubRaw::Null => Cell::Null,
            PubRaw::Str(s) => type_cow!(s, LazyPath::Exact(here), &mut cx.findings, |tcx, raw| {
                typing::publication_item(tcx, raw)
            }),
            PubRaw::Pair(kind, acc) => {
                let s = format!("{kind}:{acc}");
                type_into(&s, LazyPath::Exact(here), &mut cx.findings, |tcx, raw| {
                    typing::publication_item(tcx, raw)
                })
            }
        })
        .collect();
    insert_mtd(key, MtdValue::Publication(Cell::Value(list)), at, meta, cx);
}

/// Decodes a `colunit-*` JSON item (string or `{"column_name": ..., "param": ...}`) into `meta`.
pub(super) fn read_colunit_item<'a>(
    key: MtdKey,
    unit: &Value<'a>,
    at: &Path,
    meta: &mut Metadata<'a>,
    cx: &mut ReadCx,
) {
    match unit {
        Value::String(Cow::Borrowed(s)) => insert_mtd_borrowed(key, s, at, meta, cx),
        Value::String(Cow::Owned(s)) => insert_mtd_string(key, s, at, meta, cx),
        Value::Object(members) => read_colunit_object(key, unit, members, at, meta, cx),
        _ => cx.report(
            Code::JsonShape,
            at,
            Detail::Expected("a column unit mapping"),
        ),
    }
}

fn read_colunit_object<'a>(
    key: MtdKey,
    unit: &Value<'a>,
    members: &[(Cow<'a, str>, Value<'a>)],
    at: &Path,
    meta: &mut Metadata<'a>,
    cx: &mut ReadCx,
) {
    unknown_keys(
        members,
        &["column_name", "param"],
        LazyPath::Exact(at),
        &mut cx.findings,
    );
    let Some(Value::String(col_cow)) = unit.get("column_name") else {
        cx.report(
            Code::JsonShape,
            at,
            Detail::Expected("a column unit mapping"),
        );
        return;
    };
    let col_s = col_cow.as_ref();
    let param_at = at.clone().key("param");
    let Some(param_node) = unit.get("param") else {
        cx.report(Code::JsonShape, &param_at, Detail::Expected("a parameter"));
        return;
    };
    let Some(param) = read_param(param_node, LazyPath::Exact(&param_at), &mut cx.findings) else {
        return;
    };
    if col_s.contains(['\t', '\n']) {
        cx.report(Code::JsonText, at, Detail::None);
        return;
    }
    if col_s.contains('=') {
        insert_mtd_string(key, &format!("{col_s}={param}"), at, meta, cx);
        return;
    }
    let trimmed = col_s.trim_matches(' ');
    if trimmed.len() == col_s.len()
        && let Ok(column) = match col_cow {
            Cow::Borrowed(s) => Text::new(s),
            Cow::Owned(s) => Text::owned(s.clone()),
        }
    {
        let unit_val = ColUnit { column, param };
        insert_mtd(key, MtdValue::ColUnit(Cell::Value(unit_val)), at, meta, cx);
        return;
    }
    let col_cell = type_cow!(
        col_cow,
        LazyPath::Exact(at),
        &mut cx.findings,
        |tcx, raw| {
            let cell = typing::typed(tcx, raw, typing::Spaces::Trim, Text::new, |t| {
                (Code::TextCell, t.offset(), Detail::Text(t))
            });
            if matches!(cell, Cell::Null) {
                tcx.report(
                    Code::TextCell,
                    raw.offset,
                    raw.number,
                    Detail::Text(crate::value::text::TextError::NullLiteral),
                );
            }
            cell
        }
    );
    let cell = match col_cell {
        Cell::Value(column) => Cell::Value(ColUnit { column, param }),
        Cell::Null | Cell::Invalid(_) => Cell::Invalid(Raw::owned(format!("{col_s}={param}"))),
    };
    insert_mtd(key, MtdValue::ColUnit(cell), at, meta, cx);
}
