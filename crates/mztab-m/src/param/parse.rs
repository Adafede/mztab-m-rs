//! Parameter grammar parser and located error types.

use alloc::borrow::Cow;
use core::fmt;

use super::{Accession, Param, ParamText};
use crate::value::text::find_control;

/// What is wrong with a parameter.
///
/// # Examples
///
/// ```
/// use mztab_m::{ParamErrorKind, Param};
///
/// let err = Param::parse("[MS, , name, ]").unwrap_err();
/// assert_eq!(err.kind, ParamErrorKind::HalfCv);
/// assert_eq!(err.offset, 1);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ParamErrorKind {
    /// The input does not start with `[`.
    MissingOpenBracket,
    /// The input does not end with `]`.
    MissingCloseBracket,
    /// A quoted field is not closed.
    UnclosedQuote,
    /// Text other than spaces follows a closing quote, or a quote appears
    /// inside an unquoted field.
    StrayQuote,
    /// The number of fields is not four.
    FieldCount {
        /// The number of fields found.
        found: usize,
    },
    /// The name field is empty.
    MissingName,
    /// Exactly one of label and accession is present.
    HalfCv,
    /// A field contains a tab or a line break.
    ControlChar,
    /// An unquoted `[`, `]` or `|` appears in an extended parameter field.
    UnquotedDelimiter,
}

/// A parameter that does not follow the grammar, and where.
///
/// `offset` is a byte offset into the parsed input, suitable for turning into
/// a column number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ParamError {
    /// What is wrong.
    pub kind: ParamErrorKind,
    /// Byte offset of the problem in the input.
    pub offset: usize,
}

impl fmt::Display for ParamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.kind {
            ParamErrorKind::MissingOpenBracket => "expected `[`",
            ParamErrorKind::MissingCloseBracket => "expected `]` at the end",
            ParamErrorKind::UnclosedQuote => "unclosed double quote",
            ParamErrorKind::StrayQuote => "unexpected double quote or text after a quoted field",
            ParamErrorKind::FieldCount { found } => {
                return write!(
                    f,
                    "expected 4 comma-separated fields, found {found} (at byte {})",
                    self.offset
                );
            }
            ParamErrorKind::MissingName => "the name field is empty",
            ParamErrorKind::HalfCv => "a CV parameter needs both a label and an accession",
            ParamErrorKind::ControlChar => "tab or line break inside a parameter",
            ParamErrorKind::UnquotedDelimiter => {
                "unquoted `[`, `]` or `|` inside an extended parameter"
            }
        };
        write!(f, "{what} (at byte {})", self.offset)
    }
}

impl core::error::Error for ParamError {}

const fn err(kind: ParamErrorKind, offset: usize) -> ParamError {
    ParamError { kind, offset }
}

/// One field: its text (if non-empty) and its start offset in the input.
type Field<'a> = (Option<ParamText<'a>>, usize);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Plain,
    ExtendedOuter,
    ExtendedInner,
}

pub(super) fn parse_param(input: &str) -> Result<Param<'_>, ParamError> {
    parse(input, Mode::Plain).map(|(param, _)| param)
}

/// Parses a parameter whose value may be a nested parameter: an unquoted
/// value that starts with `[`. The nested parameter is returned apart, and
/// the outer one then has no value.
pub(super) fn parse_extended(input: &str) -> Result<(Param<'_>, Option<Param<'_>>), ParamError> {
    parse(input, Mode::ExtendedOuter)
}

fn parse(input: &str, mode: Mode) -> Result<(Param<'_>, Option<Param<'_>>), ParamError> {
    let inner = input
        .strip_prefix('[')
        .ok_or_else(|| err(ParamErrorKind::MissingOpenBracket, 0))?
        .strip_suffix(']')
        .ok_or_else(|| err(ParamErrorKind::MissingCloseBracket, input.len()))?;
    if let Some(at) = find_control(inner) {
        return Err(err(ParamErrorKind::ControlChar, at + 1));
    }
    let (
        [
            (label, label_at),
            (accession, _),
            (name, name_at),
            (value, _),
        ],
        nested,
    ) = split_fields(inner, input.len(), mode)?;
    let name = name.ok_or_else(|| err(ParamErrorKind::MissingName, name_at))?;
    let param = match (label, accession) {
        (Some(label), Some(accession)) => Param::Cv {
            label,
            accession: Accession::new(accession),
            name,
            value,
        },
        (None, None) => Param::User { name, value },
        _ => return Err(err(ParamErrorKind::HalfCv, label_at)),
    };
    let nested = nested
        .map(|(text, at)| {
            parse(text, Mode::ExtendedInner)
                .map(|(nested_param, _)| nested_param)
                .map_err(|e| err(e.kind, at + e.offset))
        })
        .transpose()?;
    Ok((param, nested))
}

/// The four fields and, with `Mode::ExtendedOuter`, the text and input offset
/// of a nested parameter in place of the fourth.
type Fields<'a> = ([Field<'a>; 4], Option<(&'a str, usize)>);

fn split_fields(inner: &str, total_len: usize, mode: Mode) -> Result<Fields<'_>, ParamError> {
    let mut fields: [Field<'_>; 4] = [(None, 0), (None, 0), (None, 0), (None, 0)];
    let mut found = 0;
    let mut rest = inner;
    let mut base = 0;
    let mut unquoted_delim = None;
    let strict_delims = mode != Mode::Plain;
    // Every field but the last ends at a comma, so there are at most
    // `inner.len() + 1` fields. The bound makes termination evident rather
    // than a consequence of the offset arithmetic.
    for _ in 0..=inner.len() {
        let value = rest.trim_start_matches(' ');
        if mode == Mode::ExtendedOuter && found == 3 && value.starts_with('[') {
            if let Some(offset) = unquoted_delim {
                return Err(err(ParamErrorKind::UnquotedDelimiter, offset));
            }
            let at = base + (rest.len() - value.len()) + 1;
            return Ok((fields, Some((value.trim_end_matches(' '), at))));
        }
        let scanned = scan_field(rest, base)?;
        if strict_delims && unquoted_delim.is_none() {
            unquoted_delim = scanned.unquoted_delim;
        }
        if let Some(slot) = fields.get_mut(found) {
            *slot = (scanned.text, base + 1);
        }
        found += 1;
        match scanned.next {
            Some((tail, next_base)) => {
                rest = tail;
                base = next_base;
            }
            None => break,
        }
    }
    if found != 4 {
        return Err(err(ParamErrorKind::FieldCount { found }, total_len - 1));
    }
    if let Some(offset) = unquoted_delim {
        return Err(err(ParamErrorKind::UnquotedDelimiter, offset));
    }
    Ok((fields, None))
}

/// Scans one field at the start of `rest` (located at `base` within `inner`).
///
/// Returns the field text (`None` when empty), the byte offset of any unquoted
/// `[`, `]` or `|`, and, if a comma ends the field, the slice and `inner` byte
/// offset after that comma. Offsets in errors are relative to the whole input,
/// which has one leading `[`.
struct ScannedField<'a> {
    text: Option<ParamText<'a>>,
    unquoted_delim: Option<usize>,
    next: Option<(&'a str, usize)>,
}

fn scan_field(rest: &str, base: usize) -> Result<ScannedField<'_>, ParamError> {
    let body = rest.trim_start_matches(' ');
    let body_at = base + (rest.len() - body.len());
    if let Some(quoted) = body.strip_prefix('"') {
        let (inside, after_quote) = quoted
            .split_once('"')
            .ok_or_else(|| err(ParamErrorKind::UnclosedQuote, body_at + 1))?;
        let after_at = body_at + inside.len() + 2;
        let tail = after_quote.trim_start_matches(' ');
        let end_at = after_at + (after_quote.len() - tail.len());
        let next = if tail.is_empty() {
            None
        } else if let Some(after_comma) = tail.strip_prefix(',') {
            Some((after_comma, end_at + 1))
        } else {
            return Err(err(ParamErrorKind::StrayQuote, end_at + 1));
        };
        let text =
            (!inside.is_empty()).then(|| ParamText::from_cow_unchecked(Cow::Borrowed(inside)));
        return Ok(ScannedField {
            text,
            unquoted_delim: None,
            next,
        });
    }
    let (prefix, after_comma) = body
        .split_once(',')
        .map_or((body, None), |(p, a)| (p, Some(a)));
    let text = prefix.trim_end_matches(' ');
    if let Some(q) = text.find('"') {
        return Err(err(ParamErrorKind::StrayQuote, body_at + q + 1));
    }
    let unquoted_delim = text.find(['[', ']', '|']).map(|d| body_at + d + 1);
    let next = after_comma.map(|a| (a, body_at + prefix.len() + 1));
    // `text` has no quote and no control character (checked by caller), so
    // only emptiness remains.
    let parsed = (!text.is_empty()).then(|| ParamText::from_cow_unchecked(Cow::Borrowed(text)));
    Ok(ScannedField {
        text: parsed,
        unquoted_delim,
        next,
    })
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::{ParamError, ParamErrorKind};
    use crate::param::Param;
    use alloc::string::ToString as _;

    fn fail(input: &str) -> Option<(ParamErrorKind, usize)> {
        Param::parse(input)
            .err()
            .map(|ParamError { kind, offset }| (kind, offset))
    }

    #[test]
    fn errors_are_located() {
        let cases: &[(&str, ParamErrorKind, usize)] = &[
            ("", ParamErrorKind::MissingOpenBracket, 0),
            (" [,,n,]", ParamErrorKind::MissingOpenBracket, 0),
            ("[,,n,", ParamErrorKind::MissingCloseBracket, 5),
            ("[,,n,] ", ParamErrorKind::MissingCloseBracket, 7),
            ("[,,n]", ParamErrorKind::FieldCount { found: 3 }, 4),
            ("[,,n,,]", ParamErrorKind::FieldCount { found: 5 }, 6),
            ("[]", ParamErrorKind::FieldCount { found: 1 }, 1),
            ("[,,,]", ParamErrorKind::MissingName, 3),
            ("[,, ,v]", ParamErrorKind::MissingName, 3),
            ("[MS,,n,]", ParamErrorKind::HalfCv, 1),
            ("[,MS:1,n,]", ParamErrorKind::HalfCv, 1),
            ("[,,\"n,]", ParamErrorKind::UnclosedQuote, 3),
            ("[,,\"n\"x,]", ParamErrorKind::StrayQuote, 6),
            ("[,,\"n\" x,]", ParamErrorKind::StrayQuote, 7),
            ("[,,a\"b,]", ParamErrorKind::StrayQuote, 4),
            ("[,,n\t,]", ParamErrorKind::ControlChar, 4),
            ("[,,n,\r]", ParamErrorKind::ControlChar, 5),
        ];
        for &(input, kind, offset) in cases {
            assert_eq!(fail(input), Some((kind, offset)), "{input:?}");
        }
        assert_eq!(
            fail(r#"[MS, MS:1, "a", "unclosed]"#),
            Some((ParamErrorKind::UnclosedQuote, 16)),
            "column offset after quoted field keeps +1 separator"
        );
    }

    #[test]
    fn error_messages() {
        let msg = |kind, offset| ParamError { kind, offset }.to_string();
        assert_eq!(
            msg(ParamErrorKind::MissingOpenBracket, 0),
            "expected `[` (at byte 0)",
            "open"
        );
        assert_eq!(
            msg(ParamErrorKind::MissingCloseBracket, 3),
            "expected `]` at the end (at byte 3)",
            "close"
        );
        assert_eq!(
            msg(ParamErrorKind::UnclosedQuote, 1),
            "unclosed double quote (at byte 1)",
            "quote"
        );
        assert_eq!(
            msg(ParamErrorKind::StrayQuote, 1),
            "unexpected double quote or text after a quoted field (at byte 1)",
            "stray"
        );
        assert_eq!(
            msg(ParamErrorKind::FieldCount { found: 2 }, 5),
            "expected 4 comma-separated fields, found 2 (at byte 5)",
            "count"
        );
        assert_eq!(
            msg(ParamErrorKind::MissingName, 1),
            "the name field is empty (at byte 1)",
            "name"
        );
        assert_eq!(
            msg(ParamErrorKind::HalfCv, 1),
            "a CV parameter needs both a label and an accession (at byte 1)",
            "half"
        );
        assert_eq!(
            msg(ParamErrorKind::ControlChar, 1),
            "tab or line break inside a parameter (at byte 1)",
            "control"
        );
        assert_eq!(
            msg(ParamErrorKind::UnquotedDelimiter, 4),
            "unquoted `[`, `]` or `|` inside an extended parameter (at byte 4)",
            "delimiter"
        );
    }
}
