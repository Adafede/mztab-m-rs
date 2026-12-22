//! Lossless source layout metadata for byte-exact TSV round trips.

use alloc::vec::Vec;

use crate::meta::key::MtdKey;
use crate::value::text::Raw;
use crate::vocab::section::Section;

/// How a line ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineEnding {
    /// `\n`.
    #[default]
    Lf,
    /// `\r\n`.
    CrLf,
    /// The last line of the input, with no line break.
    None,
}

/// Where a line was in the source: its 1-based number and its ending.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LineInfo {
    /// 1-based line number.
    pub number: u32,
    /// The line break that ended it.
    pub ending: LineEnding,
}

/// A source line that carries no model data.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ExtraLine<'a> {
    /// An empty or whitespace-only line, as written.
    Blank(Raw<'a>),
    /// A `COM` line, as written.
    Comment(Raw<'a>),
    /// A line the reader could not place, as written: an unknown prefix, a
    /// row with no header, a repeated header, or invalid UTF-8 (decoded
    /// lossily).
    Unrecognized(Raw<'a>),
}

/// The source text of a line whose canonical form differs from it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Verbatim<'a> {
    /// The line as written, without its line break.
    pub text: Raw<'a>,
    /// A fingerprint of the line's canonical form when it was read. The
    /// writer uses `text` only while the model still renders to it, so an
    /// edited value is never overwritten by stale source text.
    pub fingerprint: u64,
}

/// What a source line carried.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LineContent<'a> {
    /// The next value of this key (`colunit-*` keys repeat).
    Metadata(MtdKey),
    /// The next entry of [`Metadata::unknown`](crate::Metadata::unknown).
    UnknownMetadata,
    /// The header of a table.
    Header(Section),
    /// The next row of a table.
    Row(Section),
    /// A line with no model data.
    Extra(ExtraLine<'a>),
}

/// One line of the source, in order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SourceLine<'a> {
    /// What the line carried.
    pub content: LineContent<'a>,
    /// How it ended.
    pub ending: LineEnding,
    /// Its text, when that differs from the canonical form.
    pub verbatim: Option<Verbatim<'a>>,
}

/// What the typed model does not capture about the source text: line order,
/// line endings, blank and comment lines, and the exact text of every line
/// that is not in canonical form.
///
/// The reader fills it and the writer honours it, so `write(read(f)) == f`
/// byte for byte (except lines that were not valid UTF-8). It is empty for
/// models built in code, which are written in canonical form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceLayout<'a> {
    /// Whether the input started with a UTF-8 byte order mark.
    pub bom: bool,
    /// Every source line, in order.
    pub lines: Vec<SourceLine<'a>>,
}

impl<'a> SourceLayout<'a> {
    /// Appends a `COM` comment line to the layout.
    ///
    /// A body that is empty is stored as `"COM"`; otherwise `"COM\t<body>"` is
    /// stored. If `line` already starts with `"COM\t"` or equals `"COM"`, it
    /// is kept verbatim.
    pub fn push_comment(&mut self, line: impl Into<alloc::borrow::Cow<'a, str>>) {
        let raw = line.into();
        let text = if raw == "COM" || raw.starts_with("COM\t") {
            raw
        } else if raw.is_empty() {
            alloc::borrow::Cow::Borrowed("COM")
        } else {
            alloc::borrow::Cow::Owned(alloc::format!("COM\t{raw}"))
        };
        self.lines.push(SourceLine {
            content: LineContent::Extra(ExtraLine::Comment(Raw::from_cow(text))),
            ending: LineEnding::Lf,
            verbatim: None,
        });
    }
}
