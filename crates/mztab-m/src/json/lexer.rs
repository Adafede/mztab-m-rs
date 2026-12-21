//! RFC 8259 JSON parser and number-lexeme scanner.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

use super::value::{SyntaxError, Value};

/// Nesting deeper than this is refused (the parser recurses).
const MAX_DEPTH: usize = 128;

/// Parses one JSON text (surrounded by optional whitespace).
pub(crate) fn parse(text: &str) -> Result<Value<'_>, SyntaxError> {
    let mut p = Parser { text, at: 0 };
    let value = p.value(0)?;
    p.space();
    if p.at < text.len() {
        return Err(p.error("text after the JSON value"));
    }
    Ok(value)
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Parser<'a> {
    const fn error(&self, what: &'static str) -> SyntaxError {
        SyntaxError { at: self.at, what }
    }

    const fn offset(&self, rest: &str) -> usize {
        self.text.len() - rest.len()
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn space(&mut self) {
        let rest = self.text.get(self.at..).unwrap_or_default();
        self.at = self.offset(rest.trim_start_matches([' ', '\t', '\n', '\r']));
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        if found {
            self.at += 1;
        }
        found
    }

    fn literal(&mut self, word: &str, value: Value<'a>) -> Result<Value<'a>, SyntaxError> {
        let rest = self.text.get(self.at..).unwrap_or_default();
        if rest.starts_with(word) {
            self.at += word.len();
            Ok(value)
        } else {
            Err(self.error("invalid literal"))
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value<'a>, SyntaxError> {
        self.space();
        match self.peek() {
            None => Err(self.error("expected a value")),
            Some(b'n') => self.literal("null", Value::Null),
            Some(b't') => self.literal("true", Value::Bool(true)),
            Some(b'f') => self.literal("false", Value::Bool(false)),
            Some(b'"') => self.string().map(Value::String),
            Some(b'[' | b'{') if depth >= MAX_DEPTH => Err(self.error("nesting too deep")),
            Some(b'[') => self.array(depth),
            Some(b'{') => self.object(depth),
            Some(_) => {
                let rest = self.text.get(self.at..).unwrap_or_default();
                let len = number_len(rest).ok_or_else(|| self.error("expected a value"))?;
                self.at += len;
                Ok(Value::Number(rest.get(..len).unwrap_or_default()))
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value<'a>, SyntaxError> {
        self.at += 1;
        let mut items = Vec::new();
        self.space();
        if self.eat(b']') {
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            self.space();
            if self.eat(b']') {
                return Ok(Value::Array(items));
            }
            if !self.eat(b',') {
                return Err(self.error("expected `,` or `]`"));
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value<'a>, SyntaxError> {
        self.at += 1;
        let mut members = Vec::new();
        self.space();
        if self.eat(b'}') {
            return Ok(Value::Object(members));
        }
        loop {
            self.space();
            if self.peek() != Some(b'"') {
                return Err(self.error("expected a member name"));
            }
            let key = self.string()?;
            self.space();
            if !self.eat(b':') {
                return Err(self.error("expected `:`"));
            }
            members.push((key, self.value(depth + 1)?));
            self.space();
            if self.eat(b'}') {
                return Ok(Value::Object(members));
            }
            if !self.eat(b',') {
                return Err(self.error("expected `,` or `}`"));
            }
        }
    }

    /// A string, at its opening quote.
    fn string(&mut self) -> Result<Cow<'a, str>, SyntaxError> {
        self.at += 1;
        let start = self.at;
        let bytes = self.text.as_bytes().get(start..).unwrap_or_default();
        let stop = bytes
            .iter()
            .position(|&b| b == b'"' || b == b'\\' || b < 0x20);
        let Some(pos) = stop else {
            return Err(SyntaxError {
                at: self.text.len(),
                what: "unterminated string",
            });
        };
        let at = start + pos;
        let first = bytes.get(pos).copied();
        if first == Some(b'"') {
            self.at = at + 1;
            return Ok(Cow::Borrowed(self.text.get(start..at).unwrap_or_default()));
        }
        if first.is_some_and(|b| b < 0x20) {
            return Err(SyntaxError {
                at,
                what: "control character in string",
            });
        }
        let mut owned = String::from(self.text.get(start..at).unwrap_or_default());
        let mut chars = self.text.get(at..).unwrap_or_default().chars();
        loop {
            let cur = self.offset(chars.as_str());
            let Some(c) = chars.next() else {
                return Err(SyntaxError {
                    at: cur,
                    what: "unterminated string",
                });
            };
            match c {
                '"' => {
                    self.at = self.offset(chars.as_str());
                    return Ok(Cow::Owned(owned));
                }
                '\\' => {
                    let escaped = self.escape(&mut chars)?;
                    owned.push(escaped);
                }
                c if u32::from(c) < 0x20 => {
                    return Err(SyntaxError {
                        at: cur,
                        what: "control character in string",
                    });
                }
                c => owned.push(c),
            }
        }
    }

    /// One escape, after its backslash.
    fn escape(&self, chars: &mut core::str::Chars<'a>) -> Result<char, SyntaxError> {
        let at = self.offset(chars.as_str());
        let Some(c) = chars.next() else {
            return Err(SyntaxError {
                at,
                what: "unterminated string",
            });
        };
        Ok(match c {
            '"' => '"',
            '\\' => '\\',
            '/' => '/',
            'b' => '\u{8}',
            'f' => '\u{c}',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'u' => {
                let high = self.hex4(chars)?;
                if (0xD800..0xDC00).contains(&high) {
                    let Some(rest) = chars.as_str().strip_prefix("\\u") else {
                        return Err(SyntaxError {
                            at: self.offset(chars.as_str()),
                            what: "unpaired surrogate",
                        });
                    };
                    *chars = rest.chars();
                    let low = self.hex4(chars)?;
                    if !(0xDC00..0xE000).contains(&low) {
                        return Err(SyntaxError {
                            at: self.offset(chars.as_str()),
                            what: "unpaired surrogate",
                        });
                    }
                    let code = 0x1_0000 + ((high - 0xD800) << 10) + (low - 0xDC00);
                    // A valid pair is always a valid scalar value.
                    char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)
                } else {
                    char::from_u32(high).ok_or_else(|| SyntaxError {
                        at: self.offset(chars.as_str()),
                        what: "unpaired surrogate",
                    })?
                }
            }
            _ => {
                return Err(SyntaxError {
                    at,
                    what: "invalid escape",
                });
            }
        })
    }

    fn hex4(&self, chars: &mut core::str::Chars<'a>) -> Result<u32, SyntaxError> {
        let rest = chars.as_str();
        let digits = rest
            .get(..4)
            .filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| SyntaxError {
                at: self.offset(rest),
                what: "invalid `\\u` escape",
            })?;
        *chars = rest.get(4..).unwrap_or_default().chars();
        Ok(digits
            .chars()
            .filter_map(|c| c.to_digit(16))
            .fold(0, |acc, d| acc * 16 + d))
    }
}

/// The length of the JSON number at the start of `text`, if one is there.
fn number_len(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        bytes
            .get(from..)
            .map_or(0, |b| b.iter().take_while(|c| c.is_ascii_digit()).count())
    };
    let mut at = usize::from(bytes.first() == Some(&b'-'));
    match bytes.get(at) {
        Some(b'0') => at += 1,
        Some(b'1'..=b'9') => at += digits(at),
        _ => return None,
    }
    if bytes.get(at) == Some(&b'.') {
        let n = digits(at + 1);
        if n == 0 {
            return None;
        }
        at += 1 + n;
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        at += 1;
        if matches!(bytes.get(at), Some(b'+' | b'-')) {
            at += 1;
        }
        let n = digits(at);
        if n == 0 {
            return None;
        }
        at += n;
    }
    Some(at)
}

/// Whether `text` is exactly one JSON number.
pub(crate) fn is_number(text: &str) -> bool {
    number_len(text) == Some(text.len())
}
