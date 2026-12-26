//! JSCH JSON -> typed [`MzTab`] model, built directly without TSV round-tripping.

mod cells;
mod meta;
mod meta_values;
mod number;
mod param;
mod table;

use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

use super::lexer;
use super::schema::{SNAKE_DIALECT, TABLE_JSON_KEYS};
use super::value::Value;
use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding, Findings};
use crate::diag::location::{Location, Path};
use crate::model::document::MzTab;
use crate::model::layout::{ExtraLine, LineContent, LineEnding, SourceLayout, SourceLine};
use crate::owned::IntoOwned;
use crate::read::event::Parsed;
use crate::tsv::table::u32_of;
use crate::tsv::typing::{self, RawCell};
use crate::value::text::Raw;

/// Shared reader state: accumulated located findings and active metadata element IDs.
#[derive(Default)]
pub(super) struct ReadCx {
    pub(super) findings: Vec<Finding>,
    pub(super) ids: BTreeMap<&'static str, Vec<u32>>,
}

impl ReadCx {
    pub(super) fn report(&mut self, code: Code, at: &Path, detail: Detail) {
        self.findings
            .push(Finding::new(code, Location::Json(at.clone()), detail));
    }

    pub(super) fn report_lazy(&mut self, code: Code, at: LazyPath<'_>, detail: Detail) {
        self.findings
            .push(Finding::new(code, Location::Json(at.to_path()), detail));
    }

    pub(super) fn type_cell<'a, T: IntoOwned>(
        &mut self,
        text: &'a str,
        at: &Path,
        f: impl FnOnce(&mut typing::Cx<'_>, RawCell<'a>) -> T,
    ) -> T::Owned {
        type_into(text, LazyPath::Exact(at), &mut self.findings, f)
    }
}

/// Deferred JSON pointer path so valid table cells avoid cloning `Vec<Segment>`.
#[derive(Clone, Copy)]
pub(super) enum LazyPath<'r> {
    Exact(&'r Path),
    Row(&'r Path, u32),
    RowKey(&'r Path, u32, &'static str),
    RowIndex(&'r Path, u32, &'static str, u32),
    RowOpt(&'r Path, u32, u32),
    RowOptField(&'r Path, u32, u32, &'static str),
}

impl LazyPath<'_> {
    pub(super) fn to_path(self) -> Path {
        match self {
            Self::Exact(path) => path.clone(),
            Self::Row(table, row) => table.clone().index(row),
            Self::RowKey(table, row, key) => table.clone().index(row).key(key),
            Self::RowIndex(table, row, key, idx) => table.clone().index(row).key(key).index(idx),
            Self::RowOpt(table, row, idx) => table.clone().index(row).key("opt").index(idx),
            Self::RowOptField(table, row, idx, field) => {
                table.clone().index(row).key("opt").index(idx).key(field)
            }
        }
    }

    pub(super) const fn list_item(self, idx: u32) -> Self {
        match self {
            Self::RowKey(table, row, key) => Self::RowIndex(table, row, key, idx),
            other => other,
        }
    }
}

pub(super) fn reanchor_findings(at: LazyPath<'_>, raw: Vec<Finding>, out: &mut Vec<Finding>) {
    if raw.is_empty() {
        return;
    }
    let path = at.to_path();
    for mut finding in raw {
        finding.location = Location::Json(path.clone());
        out.push(finding);
    }
}

/// Runs a TSV cell typer on `text`, borrowing from `text`, and re-anchors findings to `at`.
pub(super) fn type_borrowed<'a, T>(
    text: &'a str,
    at: LazyPath<'_>,
    out: &mut Vec<Finding>,
    f: impl FnOnce(&mut typing::Cx<'_>, RawCell<'a>) -> T,
) -> T {
    let mut raw_findings = Vec::new();
    let mut cx = typing::Cx::new(text, 1, &mut raw_findings);
    let value = f(
        &mut cx,
        RawCell {
            text,
            number: 1,
            offset: 0,
        },
    );
    reanchor_findings(at, raw_findings, out);
    value
}

/// Runs a TSV cell typer on `text` and converts the result to `'static`.
pub(super) fn type_into<'a, T: IntoOwned>(
    text: &'a str,
    at: LazyPath<'_>,
    out: &mut Vec<Finding>,
    f: impl FnOnce(&mut typing::Cx<'_>, RawCell<'a>) -> T,
) -> T::Owned {
    type_borrowed(text, at, out, f).into_owned()
}

macro_rules! type_cow {
    ($cow:expr, $at:expr, $out:expr, $f:expr) => {
        match $cow {
            alloc::borrow::Cow::Borrowed(s) => $crate::json::read::type_borrowed(*s, $at, $out, $f),
            alloc::borrow::Cow::Owned(s) => $crate::json::read::type_into(s, $at, $out, $f),
        }
    };
}
pub(super) use type_cow;

macro_rules! type_cow_val {
    ($cow:expr, $at:expr, $out:expr, $f:expr) => {
        match $cow {
            alloc::borrow::Cow::Borrowed(s) => $crate::json::read::type_borrowed(s, $at, $out, $f),
            alloc::borrow::Cow::Owned(ref s) => $crate::json::read::type_into(s, $at, $out, $f),
        }
    };
}
pub(super) use type_cow_val;

fn take_first_member<'a>(
    members: &mut [(Cow<'a, str>, lexer::TopValue<'a>)],
    key: &str,
) -> Option<lexer::TopValue<'a>> {
    members
        .iter_mut()
        .find(|(k, _)| k == key)
        .map(|(_, v)| core::mem::replace(v, lexer::TopValue::Skipped))
}

/// Reads JSCH JSON. See the [module documentation](super).
pub(super) fn parse(input: &str) -> Parsed<'_> {
    let text = input.strip_prefix('\u{feff}').unwrap_or(input);
    let root = match lexer::parse_document(text) {
        Ok(root) => root,
        Err(e) => {
            let (line, column) = line_column(text, e.at);
            return Parsed {
                mztab: MzTab::default(),
                findings: collect(alloc::vec![Finding::new(
                    Code::JsonSyntax,
                    Location::text(line, column),
                    Detail::Expected(e.what),
                )]),
            };
        }
    };
    let mut cx = ReadCx::default();
    let mut mztab = MzTab::default();
    if let Some(comment_node) = read_document(root, &mut mztab, &mut cx) {
        mztab.layout = comments(&comment_node, &mut cx);
    }
    Parsed {
        mztab,
        findings: collect(cx.findings),
    }
}

const BOM_BYTES: &[u8] = b"\xEF\xBB\xBF";

/// Reads JSCH JSON bytes, reporting invalid UTF-8 before parsing lossy UTF-8.
pub(super) fn parse_bytes(input: &[u8]) -> Parsed<'_> {
    let bytes = input.strip_prefix(BOM_BYTES).unwrap_or(input);
    match core::str::from_utf8(bytes) {
        Ok(text) => parse(text),
        Err(error) => {
            let lossy = String::from_utf8_lossy(bytes);
            let mut parsed = parse(&lossy).into_owned();
            let valid = bytes.get(..error.valid_up_to()).unwrap_or_default();
            let text = core::str::from_utf8(valid).unwrap_or_default();
            let (line, column) = line_column(text, text.len());
            let mut findings = Findings::new();
            findings.push(Finding::new(
                Code::Utf8,
                Location::text(line, column),
                Detail::None,
            ));
            findings.extend(parsed.findings.into_vec());
            parsed.findings = findings;
            parsed
        }
    }
}

fn read_document<'a>(
    root: lexer::TopDoc<'a>,
    mztab: &mut MzTab<'a>,
    cx: &mut ReadCx,
) -> Option<Value<'a>> {
    let top = Path::new();
    let lexer::TopDoc::Object(mut members) = root else {
        cx.report(Code::JsonShape, &top, Detail::Expected("an object"));
        return None;
    };
    if members
        .iter()
        .any(|(k, _)| SNAKE_DIALECT.contains(&k.as_ref()))
    {
        cx.report(
            Code::JsonDialect,
            &top,
            Detail::Label(Cow::Borrowed("snake_case keys (MetaboScape)")),
        );
        return None;
    }
    let [summary_key, feature_key, evidence_key] = TABLE_JSON_KEYS;
    let known = [
        "metadata",
        "comment",
        summary_key,
        feature_key,
        evidence_key,
    ];
    unknown_key_names(
        members.iter().map(|(k, _)| k.as_ref()),
        &known,
        LazyPath::Exact(&top),
        &mut cx.findings,
    );
    let comment = match take_first_member(&mut members, "comment") {
        Some(lexer::TopValue::Value(v)) => Some(v),
        _ => None,
    };
    if let Some(lexer::TopValue::Value(metadata)) = take_first_member(&mut members, "metadata")
        && !metadata.is_null()
    {
        meta::read_metadata(
            &metadata,
            &Path::new().key("metadata"),
            &mut mztab.metadata,
            cx,
        );
    }
    table::read_tables(&mut members, mztab, cx);
    comment
}

/// The document's `comment` items as a layout of `COM` lines only: written
/// as TSV they follow the metadata (D-075).
fn comments<'a>(node: &Value<'a>, cx: &mut ReadCx) -> SourceLayout<'a> {
    let mut layout = SourceLayout::default();
    if node.is_null() {
        return layout;
    }
    let at = Path::new().key("comment");
    for (_, item, here) in items(node, &at, cx) {
        let Value::Object(members) = item else {
            cx.report(Code::JsonShape, &here, Detail::Expected("a comment"));
            continue;
        };
        unknown_keys(
            members,
            &["prefix", "msg", "line_number"],
            LazyPath::Exact(&here),
            &mut cx.findings,
        );
        let valid_prefix = match item.get("prefix").filter(|n| !n.is_null()) {
            Some(prefix) if !matches!(prefix, Value::String(s) if s == "COM") => {
                cx.report(
                    Code::JsonShape,
                    &here.clone().key("prefix"),
                    Detail::Expected("`COM`"),
                );
                false
            }
            _ => true,
        };
        let valid_line = match item.get("line_number").filter(|n| !n.is_null()) {
            Some(line)
                if !matches!(
                    line,
                    Value::Number(n) if number::parse_positive_int(n).is_some()
                ) =>
            {
                cx.report(
                    Code::JsonShape,
                    &here.clone().key("line_number"),
                    Detail::Expected("a positive integer"),
                );
                false
            }
            _ => true,
        };
        let msg = match item.get("msg") {
            Some(Value::String(s)) => s.as_ref(),
            Some(Value::Null) | None => "",
            Some(_) => {
                cx.report(Code::JsonShape, &here, Detail::Expected("a comment"));
                continue;
            }
        };
        if msg.contains('\n') || msg.ends_with('\r') {
            cx.report(Code::JsonText, &here, Detail::None);
            continue;
        }
        if !valid_prefix || !valid_line {
            continue;
        }
        layout.lines.push(SourceLine {
            content: LineContent::Extra(ExtraLine::Comment(Raw::owned(format!("COM\t{msg}")))),
            ending: LineEnding::Lf,
            verbatim: None,
        });
    }
    layout
}

fn collect(findings: Vec<Finding>) -> Findings {
    let mut out = Findings::new();
    out.extend(findings);
    out
}

/// The 1-based line and column (in characters) of byte `at`.
fn line_column(text: &str, at: usize) -> (u32, u32) {
    let before = text.get(..at).unwrap_or(text);
    let line = before.matches('\n').count().saturating_add(1);
    let start = before.rfind('\n').map_or(0, |n| n + 1);
    let column = before
        .get(start..)
        .map_or(0, |s| s.chars().count())
        .saturating_add(1);
    (u32_of(line), u32_of(column))
}

fn report_dup_key(findings: &mut Vec<Finding>, at: LazyPath<'_>, key: &str) {
    findings.push(Finding::new(
        Code::JsonShape,
        Location::Json(at.to_path().key(key.to_string())),
        Detail::Expected("a member only once"),
    ));
}

/// Reports keys not in `known`, and repeated keys (the first one is read).
/// Uses a `u64` bitmask for up to 64 known keys so valid objects do not allocate.
pub(super) fn unknown_key_names<'k>(
    keys: impl IntoIterator<Item = &'k str>,
    known: &[&str],
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) {
    let mut seen_known = 0_u64;
    let mut seen_unknown: Vec<&str> = Vec::new();
    for k in keys {
        if let Some(idx) = known.iter().position(|&name| name == k)
            && let Some(bit) = u32::try_from(idx).ok().and_then(|s| 1_u64.checked_shl(s))
        {
            let dup = seen_known & bit != 0;
            seen_known |= bit;
            if dup {
                report_dup_key(findings, at, k);
            }
            continue;
        }
        if seen_unknown.contains(&k) {
            report_dup_key(findings, at, k);
        } else {
            seen_unknown.push(k);
            findings.push(Finding::new(
                Code::JsonUnknownKey,
                Location::Json(at.to_path().key(k.to_string())),
                Detail::None,
            ));
        }
    }
}

/// Reports members not in `known`, and repeated members (the first one is read).
pub(super) fn unknown_keys(
    members: &[(Cow<'_, str>, Value<'_>)],
    known: &[&str],
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) {
    unknown_key_names(members.iter().map(|(k, _)| k.as_ref()), known, at, findings);
}

/// The items of an array, with their positions and pointers.
pub(super) fn items<'n, 'a>(
    node: &'n Value<'a>,
    at: &Path,
    cx: &mut ReadCx,
) -> Vec<(u32, &'n Value<'a>, Path)> {
    let Value::Array(items) = node else {
        cx.report(Code::JsonShape, at, Detail::Expected("an array"));
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .map(|(n, item)| {
            let index = u32_of(n);
            (index, item, at.clone().index(index))
        })
        .collect()
}

pub(super) fn push_shape(findings: &mut Vec<Finding>, at: LazyPath<'_>, expected: &'static str) {
    findings.push(Finding::new(
        Code::JsonShape,
        Location::Json(at.to_path()),
        Detail::Expected(expected),
    ));
}

pub(super) fn push_text(findings: &mut Vec<Finding>, at: LazyPath<'_>) {
    findings.push(Finding::new(
        Code::JsonText,
        Location::Json(at.to_path()),
        Detail::None,
    ));
}

/// Whether `text` contains control characters forbidden in a TSV cell.
pub(super) fn has_bad_tsv_chars(text: &str, ends_line: bool) -> bool {
    crate::write::render::bad_raw_reason(text, ends_line).is_some()
}

pub(super) fn single_item_is_unwritable(item: &Value<'_>) -> bool {
    matches!(item, Value::Null)
        || matches!(item, Value::String(s) if {
            let trimmed = s.trim_matches(' ');
            trimmed.is_empty() || trimmed == crate::value::NULL
        })
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use alloc::string::ToString as _;

    use super::LazyPath;
    use crate::diag::location::{Location, Path};

    #[test]
    fn lazy_path_list_item_maps_row_key_and_preserves_other() {
        let base = Path::new().key("smallMoleculeSummary");
        let item = LazyPath::RowKey(&base, 2, "smiles").list_item(1);
        assert_eq!(
            Location::Json(item.to_path()).to_string(),
            "/smallMoleculeSummary/2/smiles/1"
        );
        let exact = LazyPath::Exact(&base).list_item(3);
        assert_eq!(
            Location::Json(exact.to_path()).to_string(),
            "/smallMoleculeSummary"
        );
    }
}
