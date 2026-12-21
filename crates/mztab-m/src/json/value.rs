//! JSON AST types and string escaping helper.

use alloc::borrow::Cow;
use alloc::vec::Vec;
use core::fmt;

/// A parsed JSON value. Strings borrow the input unless they had escapes;
/// numbers keep their lexeme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Value<'a> {
    Null,
    Bool(bool),
    Number(&'a str),
    String(Cow<'a, str>),
    Array(Vec<Self>),
    /// Members in input order; duplicates are kept.
    Object(Vec<(Cow<'a, str>, Self)>),
}

impl Value<'_> {
    /// The member `key` of an object (its first occurrence).
    pub(crate) fn get(&self, key: &str) -> Option<&Self> {
        match self {
            Self::Object(members) => members.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub(crate) const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    pub(crate) fn as_array(&self) -> Option<&[Self]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }
}

const MAX_POOLED_VECS: usize = 64;

/// Reusable container vectors recycled across streamed table rows.
#[derive(Default)]
pub(crate) struct ParsePool<'a> {
    arrays: Vec<Vec<Value<'a>>>,
    objects: Vec<Vec<(Cow<'a, str>, Value<'a>)>>,
}

impl<'a> ParsePool<'a> {
    pub(crate) fn take_array(&mut self) -> Vec<Value<'a>> {
        self.arrays.pop().unwrap_or_default()
    }

    pub(crate) fn take_object(&mut self) -> Vec<(Cow<'a, str>, Value<'a>)> {
        self.objects.pop().unwrap_or_default()
    }

    pub(crate) fn recycle(&mut self, value: Value<'a>) {
        match value {
            Value::Array(mut items) => {
                while let Some(item) = items.pop() {
                    self.recycle(item);
                }
                if self.arrays.len() < MAX_POOLED_VECS {
                    self.arrays.push(items);
                }
            }
            Value::Object(mut members) => {
                while let Some((_, val)) = members.pop() {
                    self.recycle(val);
                }
                if self.objects.len() < MAX_POOLED_VECS {
                    self.objects.push(members);
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
        }
    }
}

/// Adapts a `fmt::Write` sink to JSON-escape everything written to it.
pub(crate) struct JsonEscaper<'a>(pub(crate) &'a mut dyn fmt::Write);

impl fmt::Write for JsonEscaper<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        write_escaped(self.0, s)
    }
}

/// Why the input is not JSON, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SyntaxError {
    pub(crate) at: usize,
    pub(crate) what: &'static str,
}

/// Writes `text` as a JSON-escaped quoted string to `out`.
///
/// ```
/// use mztab_m::json;
///
/// let mut out = String::new();
/// json::write_string(&mut out, "a \"b\"\x01")?;
/// assert_eq!(out, "\"a \\\"b\\\"\\u0001\"");
/// # Ok::<(), core::fmt::Error>(())
/// ```
///
/// # Errors
///
/// Returns [`fmt::Error`] if writing to `out` fails.
pub fn write_string(out: &mut dyn fmt::Write, text: &str) -> fmt::Result {
    out.write_char('"')?;
    write_escaped(out, text)?;
    out.write_char('"')
}

/// Writes the JSON-escaped body of `text` without surrounding quotes.
pub(crate) fn write_escaped(out: &mut dyn fmt::Write, text: &str) -> fmt::Result {
    let mut start = 0;
    for (idx, byte) in text.bytes().enumerate() {
        let esc = match byte {
            b'"' => "\\\"",
            b'\\' => "\\\\",
            // Escape `\r` concisely; remaining control bytes (`0x00..=0x1f`,
            // including `\t` and `\n` when present) use `\u00XX`.
            b'\r' => "\\r",
            0..=0x1f => {
                if idx > start {
                    out.write_str(text.get(start..idx).unwrap_or_default())?;
                }
                write!(out, "\\u{byte:04x}")?;
                start = idx + 1;
                continue;
            }
            _ => continue,
        };
        if idx > start {
            out.write_str(text.get(start..idx).unwrap_or_default())?;
        }
        out.write_str(esc)?;
        start = idx + 1;
    }
    if start < text.len() {
        out.write_str(text.get(start..).unwrap_or_default())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use alloc::borrow::Cow;
    use alloc::string::String;
    use alloc::vec::Vec;
    use core::fmt;

    use super::{MAX_POOLED_VECS, ParsePool, Value, write_string};

    struct NonEmptyWrite(String);

    impl fmt::Write for NonEmptyWrite {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            assert!(!s.is_empty(), "empty write_str call");
            self.0.push_str(s);
            Ok(())
        }
    }

    #[test]
    fn write_string_flushes_slices_and_escapes_boundaries() {
        let cases = [
            ("", "\"\""),
            ("plain", "\"plain\""),
            ("é 😀", "\"é 😀\""),
            ("\"", "\"\\\"\""),
            ("\"\\", "\"\\\"\\\\\""),
            ("a\"b\\c\rd\x01\x1fe", "\"a\\\"b\\\\c\\rd\\u0001\\u001fe\""),
            ("\x00x\x1f", "\"\\u0000x\\u001f\""),
        ];
        for (input, expected) in cases {
            let mut out = NonEmptyWrite(String::new());
            assert!(
                write_string(&mut out, input).is_ok(),
                "write into String: {input:?}"
            );
            assert_eq!(out.0, expected, "{input:?}");
        }
    }

    #[test]
    fn parse_pool_caps_recycled_containers() {
        let mut pool = ParsePool::default();
        let arrays = (0..=MAX_POOLED_VECS)
            .map(|_| Value::Array(Vec::new()))
            .collect();
        pool.recycle(Value::Array(arrays));
        assert_eq!(pool.arrays.len(), MAX_POOLED_VECS);

        let objects = (0..=MAX_POOLED_VECS)
            .map(|_| (Cow::Borrowed("k"), Value::Object(Vec::new())))
            .collect();
        pool.recycle(Value::Object(objects));
        assert_eq!(pool.objects.len(), MAX_POOLED_VECS);

        pool.recycle(Value::Null);
        assert!(Value::Null.as_array().is_none());
        assert!(Value::Array(Vec::new()).as_array().is_some());
    }
}
