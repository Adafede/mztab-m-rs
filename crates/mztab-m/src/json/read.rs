//! JSCH JSON -> typed [`MzTab`] model, built directly without TSV round-tripping.

mod cells;
mod meta;
mod meta_values;
mod number;
mod param;
mod table;

use alloc::borrow::Cow;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

use super::lexer;
use super::schema::{SNAKE_DIALECT, TABLE_JSON_KEYS};
use super::value::{Node, Value};
use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding, Findings};
use crate::diag::location::{Location, Path};
use crate::model::document::MzTab;
use crate::model::layout::{ExtraLine, LineContent, LineEnding, SourceLayout, SourceLine};
use crate::owned::IntoOwned;
use crate::read::event::Parsed;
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
    Key(&'r Path, &'static str),
    Index(&'r Path, &'static str, u32),
    OptValue(&'r Path, u32),
}

impl LazyPath<'_> {
    pub(super) fn to_path(self) -> Path {
        match self {
            Self::Exact(path) => path.clone(),
            Self::Key(path, key) => path.clone().key(key),
            Self::Index(path, key, idx) => path.clone().key(key).index(idx),
            Self::OptValue(path, idx) => path.clone().key("opt").index(idx).key("value"),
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

/// Runs a TSV cell typer on `text` and re-anchors every emitted finding to `at`.
pub(super) fn type_into<'a, T: IntoOwned>(
    text: &'a str,
    at: LazyPath<'_>,
    out: &mut Vec<Finding>,
    f: impl FnOnce(&mut typing::Cx<'_>, RawCell<'a>) -> T,
) -> T::Owned {
    let mut raw_findings = Vec::new();
    let mut cx = typing::Cx {
        line: text,
        number: 1,
        findings: &mut raw_findings,
    };
    let value = f(
        &mut cx,
        RawCell {
            text,
            number: 1,
            offset: 0,
        },
    );
    reanchor_findings(at, raw_findings, out);
    value.into_owned()
}

/// Reads JSCH JSON. See the [module documentation](super).
pub(super) fn parse(input: &str) -> Parsed<'static> {
    let text = input.strip_prefix('\u{feff}').unwrap_or(input);
    let root = match lexer::parse(text) {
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
    if read_document(&root, &mut mztab, &mut cx) {
        mztab.layout = comments(&root, &mut cx);
    }
    Parsed {
        mztab,
        findings: collect(cx.findings),
    }
}

const BOM_BYTES: &[u8] = b"\xEF\xBB\xBF";

/// Reads JSCH JSON bytes, reporting invalid UTF-8 before parsing lossy UTF-8.
pub(super) fn parse_bytes(input: &[u8]) -> Parsed<'static> {
    let bytes = input.strip_prefix(BOM_BYTES).unwrap_or(input);
    match core::str::from_utf8(bytes) {
        Ok(text) => parse(text),
        Err(error) => {
            let lossy = String::from_utf8_lossy(bytes);
            let mut parsed = parse(&lossy);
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

fn read_document(root: &Node<'_>, mztab: &mut MzTab<'static>, cx: &mut ReadCx) -> bool {
    let top = Path::new();
    let Value::Object(members) = &root.value else {
        cx.report(Code::JsonShape, &top, Detail::Expected("an object"));
        return false;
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
        return false;
    }
    let [summary_key, feature_key, evidence_key] = TABLE_JSON_KEYS;
    let known = [
        "metadata",
        "comment",
        summary_key,
        feature_key,
        evidence_key,
    ];
    unknown_keys(members, &known, &top, &mut cx.findings);
    if let Some(metadata) = root.get("metadata").filter(|n| !n.is_null()) {
        meta::read_metadata(
            metadata,
            &Path::new().key("metadata"),
            &mut mztab.metadata,
            cx,
        );
    }
    table::read_tables(root, mztab, cx);
    true
}

/// The document's `comment` items as a layout of `COM` lines only: written
/// as TSV they follow the metadata (D-075).
fn comments(root: &Node<'_>, cx: &mut ReadCx) -> SourceLayout<'static> {
    let mut layout = SourceLayout::default();
    let Some(node) = root.get("comment").filter(|n| !n.is_null()) else {
        return layout;
    };
    let at = Path::new().key("comment");
    for (_, item, here) in items(node, &at, cx) {
        let Value::Object(members) = &item.value else {
            cx.report(Code::JsonShape, &here, Detail::Expected("a comment"));
            continue;
        };
        unknown_keys(
            members,
            &["prefix", "msg", "line_number"],
            &here,
            &mut cx.findings,
        );
        let valid_prefix = match item.get("prefix").filter(|n| !n.is_null()) {
            Some(prefix) if !matches!(&prefix.value, Value::String(s) if s == "COM") => {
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
                    &line.value,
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
        let msg = match item.get("msg").map(|n| &n.value) {
            Some(Value::String(s)) => s.as_ref(),
            Some(Value::Null) | None => "",
            Some(_) => {
                cx.report(Code::JsonShape, &here, Detail::Expected("a comment"));
                continue;
            }
        };
        if msg.contains(['\n', '\r']) {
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
    let n = |x: usize| u32::try_from(x).unwrap_or(u32::MAX);
    (n(line), n(column))
}

/// Reports members not in `known`, and repeated members (the first one is read).
pub(super) fn unknown_keys(
    members: &[(Cow<'_, str>, Node<'_>)],
    known: &[&str],
    at: &Path,
    findings: &mut Vec<Finding>,
) {
    let mut seen = BTreeSet::new();
    for (key, _) in members {
        if !seen.insert(key.as_ref()) {
            let here = at.clone().key(key.to_string());
            findings.push(Finding::new(
                Code::JsonShape,
                Location::Json(here),
                Detail::Expected("a member only once"),
            ));
        } else if !known.contains(&key.as_ref()) {
            let here = at.clone().key(key.to_string());
            findings.push(Finding::new(
                Code::JsonUnknownKey,
                Location::Json(here),
                Detail::None,
            ));
        }
    }
}

/// The items of an array, with their positions and pointers.
pub(super) fn items<'n, 'a>(
    node: &'n Node<'a>,
    at: &Path,
    cx: &mut ReadCx,
) -> Vec<(u32, &'n Node<'a>, Path)> {
    let Value::Array(items) = &node.value else {
        cx.report(Code::JsonShape, at, Detail::Expected("an array"));
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .map(|(n, item)| {
            let index = u32::try_from(n).unwrap_or(u32::MAX);
            (index, item, at.clone().index(index))
        })
        .collect()
}

pub(super) fn shape_error<T>(cx: &mut ReadCx, at: &Path, expected: &'static str) -> Option<T> {
    cx.report(Code::JsonShape, at, Detail::Expected(expected));
    None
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

pub(super) fn single_item_is_unwritable(item: &Node<'_>) -> bool {
    matches!(&item.value, Value::Null)
        || matches!(&item.value, Value::String(s) if {
            let trimmed = s.trim_matches(' ');
            trimmed.is_empty() || trimmed == crate::value::NULL
        })
}
