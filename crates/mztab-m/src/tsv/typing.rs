//! Typing raw TSV cells into [`Cell`]s, reporting a located finding for
//! every cell (or list item) that does not type.

use alloc::vec::Vec;
use core::str::FromStr;

use super::splitter::visit_list;
use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding};
use crate::diag::location::Location;
use crate::id::{ElementId, parse_index};
use crate::model::List;
use crate::model::colunit::{SpectraRef, SpectraRefError};
use crate::param::parse::ParamError;
use crate::param::{ExtendedParam, Param};
use crate::value::NULL;
use crate::value::cell::Cell;
use crate::value::decimal::Decimal;
use crate::value::text::{Raw, Text, TextError};
use crate::vocab::field::{AmbiguityCode, PublicationItem};

/// A cell of a line: its text, its 1-based number, and its byte offset in
/// the line.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RawCell<'a> {
    pub(crate) text: &'a str,
    pub(crate) number: u32,
    pub(crate) offset: usize,
}

impl<'a> RawCell<'a> {
    /// A sub-slice of this cell starting `at` bytes in, as its own cell.
    pub(super) const fn part(self, text: &'a str, at: usize) -> Self {
        Self {
            text,
            number: self.number,
            offset: self.offset + at,
        }
    }
}

/// The line being typed and where its findings go.
pub(crate) struct Cx<'l> {
    pub(crate) line: &'l str,
    pub(crate) number: u32,
    pub(crate) findings: &'l mut Vec<Finding>,
    last_offset: usize,
    last_col: usize,
}

impl<'l> Cx<'l> {
    pub(crate) const fn new(line: &'l str, number: u32, findings: &'l mut Vec<Finding>) -> Self {
        Self {
            line,
            number,
            findings,
            last_offset: 0,
            last_col: 0,
        }
    }

    /// The location of byte `offset` of the line, in cell `cell`.
    pub(crate) fn at(&mut self, offset: usize, cell: u32) -> Location {
        Location::text(self.number, self.column(offset)).with_cell(cell)
    }

    /// The 1-based column of byte `offset`, counted in characters.
    pub(crate) fn column(&mut self, offset: usize) -> u32 {
        let clamped = offset.min(self.line.len());
        let (from, base) = if clamped >= self.last_offset {
            (self.last_offset, self.last_col)
        } else {
            (0, 0)
        };
        let slice = self.line.get(from..clamped).unwrap_or_default();
        let added = if slice.is_ascii() {
            slice.len()
        } else {
            slice.chars().count()
        };
        let col = base.saturating_add(added);
        self.last_offset = clamped;
        self.last_col = col;
        u32::try_from(col).map_or(u32::MAX, |n| n.saturating_add(1))
    }

    /// Records a finding at byte `offset` of cell `cell`.
    pub(crate) fn report(&mut self, code: Code, offset: usize, cell: u32, detail: Detail) {
        let location = self.at(offset, cell);
        self.findings.push(Finding::new(code, location, detail));
    }
}

/// Whether [`typed`] parses the text with its surrounding spaces removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spaces {
    /// Strings: spaces are part of the value (and still reported).
    Keep,
    /// Everything else: spaces are reported and ignored (DECISIONS J-01).
    Trim,
    /// A whole list cell: spaces are reported by its items, unless the cell
    /// is `null`.
    List,
}

/// What a cell is before its value is parsed: `null`, unusable, or text to
/// parse (with the byte offset where that text starts in the cell).
enum Pre<'a> {
    Null,
    Invalid(Raw<'a>),
    Parse(&'a str, usize),
}

impl<'a> Pre<'a> {
    /// Checks a cell's emptiness, surrounding spaces and `null`, reporting
    /// what it finds. Not generic, so every branch is covered once for all
    /// cell types.
    fn of(cx: &mut Cx<'_>, raw: RawCell<'a>, spaces: Spaces) -> Self {
        let trimmed = raw.text.trim_matches(' ');
        let effective = match spaces {
            Spaces::Keep => raw.text,
            Spaces::Trim | Spaces::List => trimmed,
        };
        if effective.is_empty() {
            cx.report(
                Code::TextCell,
                raw.offset,
                raw.number,
                Detail::Text(TextError::Empty),
            );
            return Self::Invalid(Raw::new(raw.text));
        }
        let padded = trimmed.len() != raw.text.len();
        if padded && (spaces != Spaces::List || effective == NULL) {
            cx.report(Code::CellWhitespace, raw.offset, raw.number, Detail::None);
        }
        if effective == NULL {
            return Self::Null;
        }
        match spaces {
            Spaces::Keep | Spaces::List => Self::Parse(raw.text, 0),
            Spaces::Trim => Self::Parse(
                trimmed,
                raw.text.len() - raw.text.trim_start_matches(' ').len(),
            ),
        }
    }
}

/// Types `raw` with `parse`. `null` gives [`Cell::Null`]; an empty (or
/// all-space) cell or a parse error gives [`Cell::Invalid`] and a finding;
/// surrounding spaces give a warning. `explain` maps a parse error to a
/// code, a byte offset inside the parsed text, and the detail.
pub(crate) fn typed<'a, T, E>(
    cx: &mut Cx<'_>,
    raw: RawCell<'a>,
    spaces: Spaces,
    parse: impl FnOnce(&'a str) -> Result<T, E>,
    explain: impl FnOnce(E) -> (Code, usize, Detail),
) -> Cell<'a, T> {
    let (input, lead) = match Pre::of(cx, raw, spaces) {
        Pre::Null => return Cell::Null,
        Pre::Invalid(raw) => return Cell::Invalid(raw),
        Pre::Parse(input, lead) => (input, lead),
    };
    match parse(input) {
        Ok(value) => Cell::Value(value),
        Err(error) => {
            let (code, at, detail) = explain(error);
            cx.report(code, raw.offset + lead + at, raw.number, detail);
            Cell::Invalid(Raw::new(raw.text))
        }
    }
}

pub(crate) fn text<'a>(cx: &mut Cx<'_>, raw: RawCell<'a>) -> Cell<'a, Text<'a>> {
    typed(cx, raw, Spaces::Keep, Text::new, |e| {
        (Code::TextCell, e.offset(), Detail::Text(e))
    })
}

pub(crate) fn param<'a>(cx: &mut Cx<'_>, raw: RawCell<'a>) -> Cell<'a, Param<'a>> {
    typed(cx, raw, Spaces::Trim, Param::parse, |e: ParamError| {
        (Code::ParamSyntax, e.offset, Detail::Param(e))
    })
}

/// Types one item of a `parameters` list, where spaces around the
/// separating `|` are allowed.
pub(crate) fn extended_param<'a>(cx: &mut Cx<'_>, raw: RawCell<'a>) -> Cell<'a, ExtendedParam<'a>> {
    let text = raw.text.trim_matches(' ');
    let lead = raw.text.len() - raw.text.trim_start_matches(' ').len();
    let item = raw.part(text, lead);
    match typed(
        cx,
        item,
        Spaces::Keep,
        ExtendedParam::parse,
        |e: ParamError| (Code::ParamSyntax, e.offset, Detail::Param(e)),
    ) {
        Cell::Invalid(_) => Cell::Invalid(Raw::new(raw.text)),
        cell => cell,
    }
}

pub(crate) fn decimal<'a>(cx: &mut Cx<'_>, raw: RawCell<'a>) -> Cell<'a, Decimal<'a>> {
    let cell = typed(cx, raw, Spaces::Trim, Decimal::parse, |e| {
        (Code::NumberSyntax, e.offset, Detail::Number(e))
    });
    if cell.value().is_some_and(|d| !d.kind().is_conforming()) {
        let lead = raw.text.len() - raw.text.trim_start_matches(' ').len();
        cx.report(
            Code::NumberForm,
            raw.offset + lead,
            raw.number,
            Detail::None,
        );
    }
    cell
}

pub(crate) fn integer<'a, T: FromStr>(cx: &mut Cx<'_>, raw: RawCell<'a>) -> Cell<'a, T> {
    typed(cx, raw, Spaces::Trim, str::parse, |_| {
        (Code::NumberSyntax, 0, Detail::Expected("an integer"))
    })
}

pub(crate) fn ambiguity<'a>(cx: &mut Cx<'_>, raw: RawCell<'a>) -> Cell<'a, AmbiguityCode> {
    typed(cx, raw, Spaces::Trim, str::parse, |_| {
        (
            Code::ValueSyntax,
            0,
            Detail::Expected("an ambiguity code `1`, `2` or `3`"),
        )
    })
}

pub(crate) fn publication_item<'a>(
    cx: &mut Cx<'_>,
    raw: RawCell<'a>,
) -> Cell<'a, PublicationItem<'a>> {
    typed(cx, raw, Spaces::Trim, PublicationItem::parse, |e| match e {
        crate::vocab::field::PublicationItemError::Qualifier => (
            Code::ValueSyntax,
            0,
            Detail::Expected("`pubmed:`, `doi:` or `uri:` followed by an accession"),
        ),
        crate::vocab::field::PublicationItemError::Accession(t) => text_after_colon(raw, t),
    })
}

/// Maps a `TextError` in the suffix after the first `:` of a trimmed cell to
/// a `TextCell` diagnostic tuple anchored past that colon.
pub(crate) fn text_after_colon(raw: RawCell<'_>, t: TextError) -> (Code, usize, Detail) {
    let at = raw
        .text
        .trim_start_matches(' ')
        .find(':')
        .map_or(0, |c| c + 1);
    (Code::TextCell, at + t.offset(), Detail::Text(t))
}

pub(crate) fn spectra_ref<'a>(cx: &mut Cx<'_>, raw: RawCell<'a>) -> Cell<'a, SpectraRef<'a>> {
    typed(cx, raw, Spaces::Trim, SpectraRef::parse, |e| match e {
        SpectraRefError::MsRun => (
            Code::ValueSyntax,
            0,
            Detail::Expected("`ms_run[n]` or `ms_run[n]:reference`"),
        ),
        SpectraRefError::Reference(t) => text_after_colon(raw, t),
    })
}

/// Parses `prefix[n]` for `I`.
pub(super) fn indexed<I: ElementId>(label: &str, prefix: &str) -> Option<I> {
    let inner = label
        .strip_prefix(prefix)?
        .strip_prefix('[')?
        .strip_suffix(']')?;
    Some(I::from_index(parse_index(inner)?))
}

pub(crate) fn reference<'a, I: ElementId>(
    cx: &mut Cx<'_>,
    raw: RawCell<'a>,
    expected: &'static str,
) -> Cell<'a, I> {
    typed(
        cx,
        raw,
        Spaces::Trim,
        |s| indexed::<I>(s, I::ELEMENT).ok_or(()),
        |()| (Code::ValueSyntax, 0, Detail::Expected(expected)),
    )
}

/// Types a `|`-separated list. A whole-cell `null` is [`Cell::Null`]; each
/// item is typed with `item`, which reports its own findings.
pub(crate) fn list<'a, T>(
    cx: &mut Cx<'_>,
    raw: RawCell<'a>,
    brackets: bool,
    mut item: impl FnMut(&mut Cx<'_>, RawCell<'a>) -> Cell<'a, T>,
) -> Cell<'a, List<'a, T>> {
    match Pre::of(cx, raw, Spaces::List) {
        Pre::Null => return Cell::Null,
        Pre::Invalid(raw) => return Cell::Invalid(raw),
        Pre::Parse(..) => {}
    }
    if !raw.text.as_bytes().contains(&b'|') {
        return Cell::Value(alloc::vec![item(cx, raw)]);
    }
    let mut items = Vec::new();
    visit_list(raw.text, brackets, |at, text| {
        items.push(item(cx, raw.part(text, at)));
    });
    Cell::Value(items)
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::Cx;
    use alloc::vec::Vec;

    #[test]
    fn cx_column_tracks_forward_and_backward_offsets() {
        let mut findings = Vec::new();
        let mut cx = Cx::new("a\té\tc", 1, &mut findings);
        assert_eq!(cx.column(0), 1);
        assert_eq!(cx.column(2), 3);
        assert_eq!(cx.column(5), 5);
        assert_eq!(cx.column(2), 3);
    }
}
