//! Direct JSON AST node decoding into typed [`Cell`], [`Param`], and metadata/row values.

use alloc::borrow::{Cow, ToOwned as _};
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::num::NonZeroU32;
use core::str::FromStr;

use super::{LazyPath, ReadCx, items, reanchor_findings, shape_error, type_into, unknown_keys};
use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding};
use crate::diag::location::{Location, Path};
use crate::id::{AssayId, ElementId, InstrumentId, MsRunId, ProtocolId, SampleId, StudyVariableId};
use crate::json::schema::{RefKind, RefsKind, Shape};
use crate::json::value::{Node, Value};
use crate::meta::key::MtdKey;
use crate::model::List;
use crate::model::colunit::{ColUnit, SpectraRef};
use crate::model::meta_value::{InsertError, MtdValue};
use crate::model::metadata::Metadata;
use crate::owned::IntoOwned as _;
use crate::param::Param;
use crate::param::text::{Accession, ParamText};
use crate::tsv::mtd::mtd_value;
use crate::tsv::splitter::Splitter;
use crate::tsv::typing::{self, RawCell};
use crate::value::NULL;
use crate::value::cell::Cell;
use crate::value::decimal::Decimal;
use crate::value::text::{PartText, Raw, Text};
use crate::vocab::field::{AmbiguityCode, PublicationItem, PublicationItemError};

/// Signals a table cell carrying unrepresentable TSV line characters (`\t`, `\n`, trailing `\r`).
pub(super) struct CellBad;

/// Whether `text` contains control characters forbidden in a TSV cell.
pub(super) fn has_bad_tsv_chars(text: &str, ends_line: bool) -> bool {
    text.contains(['\t', '\n']) || (ends_line && text.ends_with('\r'))
}

fn push_shape(findings: &mut Vec<Finding>, at: LazyPath<'_>, expected: &'static str) {
    findings.push(Finding::new(
        Code::JsonShape,
        Location::Json(at.to_path()),
        Detail::Expected(expected),
    ));
}

fn push_text(findings: &mut Vec<Finding>, at: LazyPath<'_>) {
    findings.push(Finding::new(
        Code::JsonText,
        Location::Json(at.to_path()),
        Detail::None,
    ));
}

/// Decodes a `Parameter` JSON object directly into an owned [`Param`].
pub(super) fn read_param(
    node: &Node<'_>,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Option<Param<'static>> {
    if let Value::Object(members) = &node.value {
        let path = at.to_path();
        unknown_keys(
            members,
            &["id", "cv_label", "cv_accession", "name", "value"],
            &path,
            findings,
        );
    }
    let str_field = |key: &str| -> Result<Option<&str>, ()> {
        match node.get(key).map(|n| &n.value) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if s.is_empty() => Ok(None),
            Some(Value::String(s)) => Ok(Some(s)),
            Some(_) => Err(()),
        }
    };
    let value = match node.get("value").map(|n| &n.value) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_ref())),
        Some(Value::Number(n)) => Ok(Some(*n)),
        Some(_) => Err(()),
    };
    let (Ok(label), Ok(accession), Ok(Some(name)), Ok(value)) = (
        str_field("cv_label"),
        str_field("cv_accession"),
        str_field("name"),
        value,
    ) else {
        push_shape(findings, at, "a parameter");
        return None;
    };
    let built = (|| {
        let value = value.map(ParamText::new).transpose().ok()?;
        let name = ParamText::new(name).ok()?;
        Some(match (label, accession) {
            (None, None) => Param::User { name, value },
            (Some(label), Some(accession)) => Param::Cv {
                label: ParamText::new(label).ok()?,
                accession: Accession::new(ParamText::new(accession).ok()?),
                name,
                value,
            },
            _ => return None,
        })
    })();
    built.map_or_else(
        || {
            push_shape(findings, at, "a parameter");
            None
        },
        |param| Some(param.into_owned()),
    )
}

/// Types a metadata string via the TSV metadata typer and inserts it into `meta`.
pub(super) fn insert_mtd_string(
    key: MtdKey,
    text: &str,
    at: &Path,
    meta: &mut Metadata<'static>,
    cx: &mut ReadCx,
) {
    if has_bad_tsv_chars(text, true) {
        cx.report(Code::JsonText, at, Detail::None);
        return;
    }
    let val = cx.type_cell(text, at, |tcx, raw| mtd_value(tcx, key.kind(), raw));
    insert_mtd(key, val, at, meta, cx);
}

pub(super) fn insert_mtd(
    key: MtdKey,
    val: MtdValue<'static>,
    at: &Path,
    meta: &mut Metadata<'static>,
    cx: &mut ReadCx,
) {
    if meta.insert(key, val) == Err(InsertError::Occupied) {
        cx.report(Code::DuplicateMtdKey, at, Detail::None);
    }
}

/// Decodes a JSON metadata value directly into `meta` at `key`.
pub(super) fn read_meta_field(
    node: &Node<'_>,
    shape: Shape,
    key: MtdKey,
    at: &Path,
    meta: &mut Metadata<'static>,
    cx: &mut ReadCx,
) {
    match (&node.value, shape) {
        (Value::Null, _) => {}
        (Value::String(s), _) => insert_mtd_string(key, s, at, meta, cx),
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
        _ => {
            shape_error::<()>(cx, at, expected_shape(shape));
        }
    }
}

const fn expected_shape(shape: Shape) -> &'static str {
    match shape {
        Shape::Text | Shape::Strings => "a string",
        Shape::TextOrParam => "a string or a parameter",
        Shape::Param | Shape::Indexed => "a parameter",
        Shape::Params => "an array of parameters",
        Shape::Ref(_) => "an integer",
        Shape::Refs(_) => "an array of integers",
        Shape::Publication => "an array of publication items",
    }
}

fn single_item_is_unwritable(item: &Node<'_>) -> bool {
    matches!(&item.value, Value::Null)
        || matches!(&item.value, Value::String(s) if {
            let trimmed = s.trim_matches(' ');
            trimmed.is_empty() || trimmed == NULL
        })
}

fn read_meta_params(
    node: &Node<'_>,
    key: MtdKey,
    at: &Path,
    meta: &mut Metadata<'static>,
    cx: &mut ReadCx,
) {
    enum ItemKind<'a> {
        Null,
        Obj(Param<'static>),
        Str(&'a str),
    }

    let raw_items = items(node, at, cx);
    if raw_items.is_empty() {
        return;
    }
    let single = raw_items.len() == 1;
    let last = raw_items.len() - 1;
    let mut splitter = Splitter::new(true);
    let mut needs_tsv_join = false;
    let mut collected = Vec::with_capacity(raw_items.len());
    let mut aborted = false;
    for (idx, item, here) in &raw_items {
        if single && single_item_is_unwritable(item) {
            cx.report(Code::JsonText, here, Detail::None);
            aborted = true;
            continue;
        }
        match &item.value {
            Value::Null => collected.push(ItemKind::Null),
            Value::String(s) => {
                if has_bad_tsv_chars(s, usize::try_from(*idx).unwrap_or(usize::MAX) == last) {
                    cx.report(Code::JsonText, here, Detail::None);
                    return;
                }
                if s.bytes().any(|b| splitter.step(b)) || !splitter.at_rest() {
                    needs_tsv_join = true;
                }
                collected.push(ItemKind::Str(s.as_ref()));
            }
            Value::Object(_) => {
                if let Some(p) = read_param(item, LazyPath::Exact(here), &mut cx.findings) {
                    collected.push(ItemKind::Obj(p));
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
    if aborted {
        return;
    }
    if needs_tsv_join {
        let mut joined = String::new();
        for (i, item) in collected.into_iter().enumerate() {
            if i > 0 {
                joined.push('|');
            }
            match item {
                ItemKind::Null => joined.push_str(NULL),
                ItemKind::Str(s) => joined.push_str(s),
                ItemKind::Obj(p) => joined.push_str(&p.to_string()),
            }
        }
        let val = cx.type_cell(&joined, at, |tcx, raw| mtd_value(tcx, key.kind(), raw));
        insert_mtd(key, val, at, meta, cx);
        return;
    }
    let out = collected
        .into_iter()
        .zip(&raw_items)
        .map(|(item, (_, _, here))| match item {
            ItemKind::Null => Cell::Null,
            ItemKind::Obj(p) => Cell::Value(p),
            ItemKind::Str(s) => cx.type_cell(s, here, typing::param),
        })
        .collect();
    insert_mtd(key, MtdValue::ParamList(Cell::Value(out)), at, meta, cx);
}

enum RefItem<'a> {
    Null,
    Id(NonZeroU32),
    BadNum(String),
    Str(&'a str),
}

enum MetaScanItem {
    Ok,
    Pipe,
    Error,
}

fn scan_meta_array<'n, 'a>(
    raw_items: &[(u32, &'n Node<'a>, Path)],
    cx: &mut ReadCx,
    visit: &mut dyn FnMut(&'n Node<'a>, &Path, &mut Vec<Finding>) -> MetaScanItem,
) -> bool {
    if raw_items.is_empty() {
        return false;
    }
    let single = raw_items.len() == 1;
    let last = raw_items.len() - 1;
    let mut bad_line_at: Option<Path> = None;
    let mut aborted = false;
    for (idx, item, here) in raw_items {
        if let Value::String(s) = &item.value
            && has_bad_tsv_chars(s, usize::try_from(*idx).unwrap_or(usize::MAX) == last)
        {
            bad_line_at.get_or_insert_with(|| here.clone());
        }
        if single && single_item_is_unwritable(item) {
            cx.report(Code::JsonText, here, Detail::None);
            aborted = true;
            continue;
        }
        if let Value::String(s) = &item.value
            && s.contains('|')
        {
            cx.report(Code::JsonText, here, Detail::None);
            aborted = true;
            continue;
        }
        match visit(item, here, &mut cx.findings) {
            MetaScanItem::Ok => {}
            MetaScanItem::Pipe => {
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

fn read_meta_refs(
    node: &Node<'_>,
    kind: RefsKind,
    key: MtdKey,
    at: &Path,
    meta: &mut Metadata<'static>,
    cx: &mut ReadCx,
) {
    let element = kind.element();
    let raw_items = items(node, at, cx);
    let mut parsed = Vec::with_capacity(raw_items.len());
    if !scan_meta_array(&raw_items, cx, &mut |item, here, findings| {
        match &item.value {
            Value::Null => parsed.push(RefItem::Null),
            Value::String(s) => parsed.push(RefItem::Str(s.as_ref())),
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

fn build_ref_cells<I: From<NonZeroU32> + ElementId + crate::owned::IntoOwned<Owned = I>>(
    parsed: &[RefItem<'_>],
    raw_items: &[(u32, &Node<'_>, Path)],
    expected: &'static str,
    findings: &mut Vec<Finding>,
) -> List<'static, I> {
    let mut out = Vec::with_capacity(parsed.len());
    for (item, (_, _, here)) in parsed.iter().zip(raw_items) {
        let cell = match item {
            RefItem::Null => Cell::Null,
            RefItem::Id(id) => Cell::Value(I::from(*id)),
            RefItem::BadNum(s) => type_into(s, LazyPath::Exact(here), findings, |tcx, raw| {
                typing::reference::<I>(tcx, raw, expected)
            }),
            RefItem::Str(s) => type_into(s, LazyPath::Exact(here), findings, |tcx, raw| {
                typing::reference::<I>(tcx, raw, expected)
            }),
        };
        out.push(cell);
    }
    out
}

fn read_meta_publications(
    node: &Node<'_>,
    key: MtdKey,
    at: &Path,
    meta: &mut Metadata<'static>,
    cx: &mut ReadCx,
) {
    enum PubRaw<'a> {
        Null,
        Str(&'a str),
        Pair(&'a str, &'a str),
    }
    let raw_items = items(node, at, cx);
    let mut parsed = Vec::with_capacity(raw_items.len());
    if !scan_meta_array(&raw_items, cx, &mut |item, here, findings| {
        match &item.value {
            Value::Null => parsed.push(PubRaw::Null),
            Value::String(s) => parsed.push(PubRaw::Str(s.as_ref())),
            Value::Object(members) => {
                unknown_keys(members, &["type", "accession"], here, findings);
                let field = |k: &str| match item.get(k).map(|n| &n.value) {
                    Some(Value::String(s)) => Some(s.as_ref()),
                    _ => None,
                };
                match (field("type"), field("accession")) {
                    (Some(kind), Some(acc)) if kind.contains('|') || acc.contains('|') => {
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
        .map(|(item, (_, _, here))| {
            let s: Cow<'_, str> = match item {
                PubRaw::Null => return Cell::Null,
                PubRaw::Str(s) => Cow::Borrowed(s),
                PubRaw::Pair(kind, acc) => Cow::Owned(format!("{kind}:{acc}")),
            };
            type_pub_item(&s, here, &mut cx.findings)
        })
        .collect();
    insert_mtd(key, MtdValue::Publication(Cell::Value(list)), at, meta, cx);
}

fn type_pub_item(
    s: &str,
    at: &Path,
    findings: &mut Vec<Finding>,
) -> Cell<'static, PublicationItem<'static>> {
    type_into(s, LazyPath::Exact(at), findings, |tcx, raw| {
        typing::typed(
            tcx,
            raw,
            typing::Spaces::Trim,
            PublicationItem::parse,
            |e| match e {
                PublicationItemError::Qualifier => (
                    Code::ValueSyntax,
                    0,
                    Detail::Expected("`pubmed:`, `doi:` or `uri:` followed by an accession"),
                ),
                PublicationItemError::Accession(t) => typing::text_after_colon(raw, t),
            },
        )
    })
}

/// Decodes a `colunit-*` JSON item (string or `{"column_name": ..., "param": ...}`) into `meta`.
pub(super) fn read_colunit_item(
    key: MtdKey,
    unit: &Node<'_>,
    at: &Path,
    meta: &mut Metadata<'static>,
    cx: &mut ReadCx,
) {
    match &unit.value {
        Value::String(s) => insert_mtd_string(key, s, at, meta, cx),
        Value::Object(members) => {
            unknown_keys(members, &["column_name", "param"], at, &mut cx.findings);
            let Some(Value::String(col_s)) = unit.get("column_name").map(|n| &n.value) else {
                shape_error::<()>(cx, at, "a column unit mapping");
                return;
            };
            let col_s = col_s.as_ref();
            let param_at = at.clone().key("param");
            let Some(param_node) = unit.get("param") else {
                shape_error::<()>(cx, &param_at, "a parameter");
                return;
            };
            let Some(param) = read_param(param_node, LazyPath::Exact(&param_at), &mut cx.findings)
            else {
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
                && let Ok(column) = Text::new(col_s)
            {
                let unit_val = ColUnit {
                    column: column.into_owned(),
                    param,
                };
                insert_mtd(key, MtdValue::ColUnit(Cell::Value(unit_val)), at, meta, cx);
            } else {
                let col_cell = cx.type_cell(col_s, at, |tcx, raw| {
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
                });
                let cell = match col_cell {
                    Cell::Value(column) => Cell::Value(ColUnit { column, param }),
                    Cell::Null | Cell::Invalid(_) => {
                        Cell::Invalid(Raw::owned(format!("{col_s}={param}")))
                    }
                };
                insert_mtd(key, MtdValue::ColUnit(cell), at, meta, cx);
            }
        }
        _ => {
            shape_error::<()>(cx, at, "a column unit mapping");
        }
    }
}

/// Converts a JSON number with an integer value (`1e1`, `1.0`, `1.50e1`) to its integer string.
pub(super) fn plain_int(lexeme: &str) -> Option<String> {
    let p = plain(lexeme);
    if p.contains(['e', 'E']) {
        return None;
    }
    let int = if let Some((int, frac)) = p.split_once('.') {
        if !frac.bytes().all(|b| b == b'0') {
            return None;
        }
        int
    } else {
        p.as_ref()
    };
    Some(if int == "-0" {
        "0".to_string()
    } else {
        int.to_string()
    })
}

/// Parses a JSON number as a positive `NonZeroU32` (accepting `1.0`, `1e1`, `1.50e1`).
pub(super) fn parse_positive_int(lexeme: &str) -> Option<NonZeroU32> {
    let int = plain_int(lexeme)?;
    int.parse::<u32>().ok().and_then(NonZeroU32::new)
}

const MAX_EXPONENT_EXPANSION: i64 = 1000;

/// A JSON number in plain decimal notation (`mzTab` forbids exponents): `1.5e3` -> `1500`.
pub(super) fn plain(lexeme: &str) -> Cow<'_, str> {
    let Some((mantissa, exponent)) = lexeme.split_once(['e', 'E']) else {
        return Cow::Borrowed(lexeme);
    };
    let (sign, mantissa) = mantissa
        .strip_prefix('-')
        .map_or(("", mantissa), |m| ("-", m));
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{int}{frac}");
    if digits.bytes().all(|b| b == b'0') {
        return Cow::Owned(format!("{sign}0"));
    }
    let Ok(exponent) = exponent.parse::<i64>() else {
        return Cow::Borrowed(lexeme);
    };
    let point = i64::try_from(int.len())
        .unwrap_or(i64::MAX)
        .saturating_add(exponent);
    let len = i64::try_from(digits.len()).unwrap_or(i64::MAX);
    if point < -MAX_EXPONENT_EXPANSION || point.saturating_sub(len) > MAX_EXPONENT_EXPANSION {
        return Cow::Borrowed(lexeme);
    }
    let (int, frac) = if point <= 0 {
        let zeros = "0".repeat(usize::try_from(-point).unwrap_or(0));
        ("0".to_string(), format!("{zeros}{digits}"))
    } else if point >= len {
        let zeros = "0".repeat(usize::try_from(point - len).unwrap_or(0));
        (format!("{digits}{zeros}"), String::new())
    } else {
        let at = usize::try_from(point).unwrap_or(0);
        let (i, f) = digits.split_at(at);
        (i.to_string(), f.to_string())
    };
    let int = int.trim_start_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    if frac.is_empty() {
        Cow::Owned(format!("{sign}{int}"))
    } else {
        Cow::Owned(format!("{sign}{int}.{frac}"))
    }
}

// --- Table cell decoders ---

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

enum IntInput<'a> {
    Null,
    Str(&'a str),
    Num(Cow<'a, str>),
    BadShape,
}

fn prepare_int_input<'a>(
    node: Option<&'a Node<'a>>,
    is_last: bool,
) -> Result<IntInput<'a>, CellBad> {
    let Some(node) = node else {
        return Ok(IntInput::Null);
    };
    Ok(match &node.value {
        Value::Null => IntInput::Null,
        Value::String(s) => IntInput::Str(check_row_string(s, is_last)?),
        Value::Number(n) => {
            if n.contains(['.', 'e', 'E']) {
                IntInput::Num(plain_int(n).map_or_else(|| plain(n), Cow::Owned))
            } else {
                IntInput::Num(Cow::Borrowed(n))
            }
        }
        _ => IntInput::BadShape,
    })
}

enum IntCell<'a> {
    Null,
    Str(&'a str),
    Num(Cow<'a, str>),
}

fn prepare_int_cell<'a>(
    node: Option<&'a Node<'a>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<IntCell<'a>, CellBad> {
    match prepare_int_input(node, is_last)? {
        IntInput::Null => Ok(IntCell::Null),
        IntInput::Str(s) => Ok(IntCell::Str(s)),
        IntInput::Num(s) => Ok(IntCell::Num(s)),
        IntInput::BadShape => {
            push_shape(findings, at, "an integer");
            Ok(IntCell::Null)
        }
    }
}

pub(super) fn cell_int<T: FromStr + crate::owned::IntoOwned<Owned = T> + 'static>(
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<Cell<'static, T>, CellBad> {
    match prepare_int_cell(node, is_last, at, findings)? {
        IntCell::Null => Ok(Cell::Null),
        IntCell::Str(s) => Ok(type_into(s, at, findings, typing::integer::<T>)),
        IntCell::Num(s) => Ok(s.parse::<T>().map_or_else(
            |_| type_into(&s, at, findings, typing::integer::<T>),
            Cell::Value,
        )),
    }
}

enum RowListKind<'n> {
    Null,
    Tsv(&'n str),
    Array,
}

type RowListVisit<'v, 'n, 'a> =
    &'v mut dyn FnMut(&'n Node<'a>, bool, LazyPath<'_>, &mut Vec<Finding>) -> Result<bool, CellBad>;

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
                if !visit(item, is_last && idx == last, item_at, findings)? {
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
    ) -> Result<Option<Cell<'static, T>>, CellBad>,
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
            decode_item(item, item_last, item_at, f)?.map_or(Ok(false), |cell| {
                out.push(cell);
                Ok(true)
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
        |item, item_last, item_at, f| match &item.value {
            Value::Null => Ok(Some(Cell::Null)),
            Value::String(_) => cell_text(Some(item), item_last, item_at, f).map(Some),
            _ => {
                push_shape(f, item_at, "a string");
                Ok(None)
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
        |item, item_last, item_at, f| match &item.value {
            Value::Null => Ok(Some(Cell::Null)),
            Value::String(_) | Value::Number(_) => {
                cell_decimal(Some(item), item_last, item_at, f).map(Some)
            }
            _ => {
                push_shape(f, item_at, "a number");
                Ok(None)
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
        |item, item_last, item_at, f| match &item.value {
            Value::Null => Ok(Some(Cell::Null)),
            Value::String(_) | Value::Number(_) => {
                cell_int::<u32>(Some(item), item_last, item_at, f).map(Some)
            }
            _ => {
                push_shape(f, item_at, "an integer");
                Ok(None)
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
        |item, item_last, item_at, f| Ok(decode_spectra_ref_item(item, item_last, item_at, f)),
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
