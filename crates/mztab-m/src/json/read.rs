//! JSCH JSON -> model, through TSV text.
//!
//! Each JSON value is carried into the TSV line that holds it, and the
//! TSV reader types the result; its findings are then relocated to JSON
//! pointers. A string where a structured value is expected is taken as
//! that value's TSV text, so whatever the writer could not express in JSON
//! form reads back unchanged.

mod emit;
mod meta;
mod table;
mod tsv;

use alloc::borrow::Cow;
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

use super::lexer;
use super::schema::{SNAKE_DIALECT, TABLES};
use super::value::{Node, Value};
use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding, Findings};
use crate::diag::location::{Location, Path};
use crate::owned::IntoOwned as _;
use crate::read::event::Parsed;

use tsv::{ColKind, Tsv, mtd};

/// Reads JSCH JSON. See the [module documentation](super).
pub(super) fn parse(input: &str) -> Parsed<'static> {
    let mut findings = Vec::new();
    let text = input.strip_prefix('\u{feff}').unwrap_or(input);
    let root = match lexer::parse(text) {
        Ok(root) => root,
        Err(e) => {
            let (line, column) = line_column(text, e.at);
            findings.push(Finding::new(
                Code::JsonSyntax,
                Location::text(line, column),
                Detail::Expected(e.what),
            ));
            return Parsed {
                mztab: crate::model::document::MzTab::default(),
                findings: collect(findings),
            };
        }
    };
    let mut tsv = Tsv::default();
    let layout = if transcode(&root, &mut tsv) {
        comments(&root, &mut tsv)
    } else {
        crate::model::layout::SourceLayout::default()
    };
    let parsed = crate::read::builder::parse(&tsv.text);
    let mut mztab = parsed.mztab.into_owned();
    mztab.layout = layout;
    findings.append(&mut tsv.findings);
    for mut finding in parsed.findings.into_vec() {
        finding.location = tsv.relocate(&finding.location);
        findings.push(finding);
    }
    Parsed {
        mztab,
        findings: collect(findings),
    }
}

/// Reads JSCH JSON bytes, reporting invalid UTF-8 before parsing lossy UTF-8.
pub(super) fn parse_bytes(input: &[u8]) -> Parsed<'static> {
    match core::str::from_utf8(input) {
        Ok(text) => parse(text),
        Err(error) => {
            let lossy = String::from_utf8_lossy(input);
            let mut parsed = parse(&lossy);
            let valid = input.get(..error.valid_up_to()).unwrap_or_default();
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

/// The document's `comment` items as a layout of `COM` lines only: written
/// as TSV they follow the metadata (D-075).
fn comments(root: &Node<'_>, tsv: &mut Tsv) -> crate::model::layout::SourceLayout<'static> {
    use crate::model::layout::{ExtraLine, LineContent, LineEnding, SourceLayout, SourceLine};
    let mut layout = SourceLayout::default();
    let Some(node) = root.get("comment").filter(|n| !n.is_null()) else {
        return layout;
    };
    let at = Path::new().key("comment");
    for (_, item, here) in items(node, &at, tsv) {
        let Value::Object(members) = &item.value else {
            tsv.report(Code::JsonShape, &here, Detail::Expected("a comment"));
            continue;
        };
        unknown_keys(members, &["prefix", "msg", "line_number"], &here, tsv);
        let valid_prefix = match item.get("prefix").filter(|n| !n.is_null()) {
            Some(prefix) if !matches!(&prefix.value, Value::String(s) if s == "COM") => {
                tsv.report(
                    Code::JsonShape,
                    &here.clone().key("prefix"),
                    Detail::Expected("`COM`"),
                );
                false
            }
            _ => true,
        };
        let valid_line = match item.get("line_number").filter(|n| !n.is_null()) {
            Some(line) if !matches!(&line.value, Value::Number(n) if emit::parse_positive_int(n).is_some()) =>
            {
                tsv.report(
                    Code::JsonShape,
                    &here.clone().key("line_number"),
                    Detail::Expected("a positive integer"),
                );
                false
            }
            _ => true,
        };
        let msg = match item.get("msg").map(|n| &n.value) {
            Some(Value::String(s)) => s.to_string(),
            Some(Value::Null) | None => String::new(),
            Some(_) => {
                tsv.report(Code::JsonShape, &here, Detail::Expected("a comment"));
                continue;
            }
        };
        if msg.contains(['\n', '\r']) {
            tsv.report(Code::JsonText, &here, Detail::None);
            continue;
        }
        if !valid_prefix || !valid_line {
            continue;
        }
        layout.lines.push(SourceLine {
            content: LineContent::Extra(ExtraLine::Comment(crate::value::text::Raw::owned(
                format!("COM\t{msg}"),
            ))),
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

fn transcode(root: &Node<'_>, tsv: &mut Tsv) -> bool {
    let top = Path::new();
    let Value::Object(members) = &root.value else {
        tsv.report(Code::JsonShape, &top, Detail::Expected("an object"));
        return false;
    };
    if members
        .iter()
        .any(|(k, _)| SNAKE_DIALECT.contains(&k.as_ref()))
    {
        tsv.report(
            Code::JsonDialect,
            &top,
            Detail::Label(Cow::Borrowed("snake_case keys (MetaboScape)")),
        );
        return false;
    }
    let [ref sml, ref smf, ref sme] = TABLES;
    let known = ["metadata", "comment", sml.json, smf.json, sme.json];
    unknown_keys(members, &known, &top, tsv);
    if let Some(metadata) = root.get("metadata").filter(|n| !n.is_null()) {
        meta::metadata_lines(metadata, &Path::new().key("metadata"), tsv);
    }
    for table in &TABLES {
        if let Some(rows) = root.get(table.json).filter(|n| !n.is_null()) {
            table::table_lines(table, rows, &Path::new().key(table.json), tsv);
        }
    }
    true
}

/// Reports members not in `known`, and repeated members (the first one is read).
fn unknown_keys(members: &[(Cow<'_, str>, Node<'_>)], known: &[&str], at: &Path, tsv: &mut Tsv) {
    let mut seen = BTreeSet::new();
    for (key, _) in members {
        if !seen.insert(key.as_ref()) {
            let here = at.clone().key(key.to_string());
            tsv.report(
                Code::JsonShape,
                &here,
                Detail::Expected("a member only once"),
            );
        } else if !known.contains(&key.as_ref()) {
            let here = at.clone().key(key.to_string());
            tsv.report(Code::JsonUnknownKey, &here, Detail::None);
        }
    }
}

/// The items of an array, with their positions and pointers.
fn items<'n, 'a>(node: &'n Node<'a>, at: &Path, tsv: &mut Tsv) -> Vec<(u32, &'n Node<'a>, Path)> {
    let Value::Array(items) = &node.value else {
        tsv.report(Code::JsonShape, at, Detail::Expected("an array"));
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

fn shape_error<T>(tsv: &mut Tsv, at: &Path, expected: &'static str) -> Option<T> {
    tsv.report(Code::JsonShape, at, Detail::Expected(expected));
    None
}
