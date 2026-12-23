//! RFC 8259 JSON parser, zero-alloc skipping scanner, and number-lexeme scanner.

use alloc::borrow::Cow;
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use super::schema::TABLE_JSON_KEYS;
use super::value::{ParsePool, SyntaxError, Value};

/// Nesting deeper than this is refused (the parser recurses).
const MAX_DEPTH: usize = 128;

/// A row object field seen while scanning a JSON table array.
pub(crate) struct ScannedField<'a> {
    pub(crate) key: Cow<'a, str>,
    pub(crate) max_len: Option<usize>,
}

/// First-seen order of fields, array-valued fields, and `opt` identifiers in a table.
pub(crate) enum ScanOrder {
    Field(usize),
    Array(usize),
    Opt(usize),
}

/// Schema-agnostic metadata collected during the single syntax-validation pass
/// over a JSON table array slice (`[...]`).
pub(crate) struct RawTableScan<'a> {
    pub(crate) slice: &'a str,
    pub(crate) row_count: usize,
    pub(crate) has_object: bool,
    pub(crate) fields: Vec<ScannedField<'a>>,
    pub(crate) opt_idents: Vec<Cow<'a, str>>,
    pub(crate) order: Vec<ScanOrder>,
}

/// Top-level member value returned by [`parse_document`].
pub(crate) enum TopValue<'a> {
    /// Materialized DOM value (`metadata`, `comment`).
    Value(Value<'a>),
    /// Syntax-validated and scanned JSON table array slice (`[...]`).
    TableArray(RawTableScan<'a>),
    /// JSON `null` for a table section.
    Null,
    /// Syntax-validated non-null, non-array value for a table section.
    NotArray,
    /// Syntax-validated value whose contents are not needed (unknown top-level key).
    Skipped,
}

/// Top-level document returned by [`parse_document`].
pub(crate) enum TopDoc<'a> {
    /// Valid JSON whose root is not an object.
    NonObject,
    /// Object members in input order (duplicates preserved).
    Object(Vec<(Cow<'a, str>, TopValue<'a>)>),
}

/// Parses a top-level JSCH JSON document, materializing only `metadata` and
/// `comment` while validating and scanning table arrays for streaming decoding.
pub(crate) fn parse_document(text: &str) -> Result<TopDoc<'_>, SyntaxError> {
    let mut p = Parser { text, at: 0 };
    p.space();
    if p.peek() != Some(b'{') {
        p.value(0, &mut SkipBuilder)?;
        p.space();
        if p.at < text.len() {
            return Err(p.error("text after the JSON value"));
        }
        return Ok(TopDoc::NonObject);
    }
    p.at += 1;
    let mut pool = ParsePool::default();
    let mut members = Vec::new();
    p.space();
    if !p.eat(b'}') {
        loop {
            p.space();
            if p.peek() != Some(b'"') {
                return Err(p.error("expected a member name"));
            }
            let key = p.string(true)?.unwrap_or(Cow::Borrowed(""));
            p.space();
            if !p.eat(b':') {
                return Err(p.error("expected `:`"));
            }
            p.space();
            let val = if key == "metadata" || key == "comment" {
                TopValue::Value(p.value(1, &mut DomBuilder(&mut pool))?)
            } else if TABLE_JSON_KEYS.contains(&key.as_ref()) {
                match p.peek() {
                    Some(b'[') => {
                        let start = p.at;
                        let mut scan = TableScanBuilder::default();
                        p.value(1, &mut scan)?;
                        let slice = text.get(start..p.at).unwrap_or_default();
                        TopValue::TableArray(scan.finish(slice))
                    }
                    Some(b'n') => {
                        p.value(1, &mut SkipBuilder)?;
                        TopValue::Null
                    }
                    _ => {
                        p.value(1, &mut SkipBuilder)?;
                        TopValue::NotArray
                    }
                }
            } else {
                p.value(1, &mut SkipBuilder)?;
                TopValue::Skipped
            };
            members.push((key, val));
            p.space();
            if p.eat(b'}') {
                break;
            }
            if !p.eat(b',') {
                return Err(p.error("expected `,` or `}`"));
            }
        }
    }
    p.space();
    if p.at < text.len() {
        return Err(p.error("text after the JSON value"));
    }
    Ok(TopDoc::Object(members))
}

/// Scanner over a syntax-validated JSON array slice (`[...]`) yielding one DOM row at a time.
pub(crate) struct ArrayScanner<'a> {
    parser: Parser<'a>,
    first: bool,
}

impl<'a> ArrayScanner<'a> {
    /// Creates a scanner positioned just after the opening `[`.
    pub(crate) const fn new(slice: &'a str) -> Self {
        Self {
            parser: Parser { text: slice, at: 1 },
            first: true,
        }
    }

    /// Advances to the next array element, returning `false` at `]`.
    pub(crate) fn next_elem(&mut self) -> bool {
        self.parser.space();
        if self.parser.peek() == Some(b']') {
            return false;
        }
        if !self.first {
            let _ = self.parser.eat(b',');
            self.parser.space();
        }
        self.first = false;
        true
    }

    /// Materializes one JSON value using `pool`.
    pub(crate) fn parse_value(&mut self, pool: &mut ParsePool<'a>) -> Value<'a> {
        self.parser
            .value(2, &mut DomBuilder(pool))
            .unwrap_or(Value::Null)
    }
}

trait ValueBuilder<'a> {
    const NEEDS_STRING: bool;
    type Out;
    type Arr;
    type Obj;

    fn needs_key(&self, _depth: usize) -> bool {
        Self::NEEDS_STRING
    }
    fn needs_str(&self, _depth: usize) -> bool {
        Self::NEEDS_STRING
    }
    fn before_field(&mut self, _depth: usize, _key: Option<&str>) {}

    fn null(&mut self) -> Self::Out;
    fn boolean(&mut self, b: bool) -> Self::Out;
    fn number(&mut self, s: &'a str) -> Self::Out;
    fn string(&mut self, depth: usize, s: Option<Cow<'a, str>>) -> Self::Out;
    fn new_array(&mut self, depth: usize) -> Self::Arr;
    fn push_array(&mut self, depth: usize, arr: &mut Self::Arr, val: Self::Out);
    fn finish_array(&mut self, depth: usize, arr: Self::Arr) -> Self::Out;
    fn new_object(&mut self, depth: usize) -> Self::Obj;
    fn push_object(
        &mut self,
        depth: usize,
        obj: &mut Self::Obj,
        key: Option<Cow<'a, str>>,
        val: Self::Out,
    );
    fn finish_object(&mut self, depth: usize, obj: Self::Obj) -> Self::Out;
}

struct DomBuilder<'p, 'a>(&'p mut ParsePool<'a>);

impl<'a> ValueBuilder<'a> for DomBuilder<'_, 'a> {
    const NEEDS_STRING: bool = true;
    type Out = Value<'a>;
    type Arr = Vec<Value<'a>>;
    type Obj = Vec<(Cow<'a, str>, Value<'a>)>;

    fn null(&mut self) -> Self::Out {
        Value::Null
    }

    fn boolean(&mut self, b: bool) -> Self::Out {
        Value::Bool(b)
    }

    fn number(&mut self, s: &'a str) -> Self::Out {
        Value::Number(s)
    }

    fn string(&mut self, _depth: usize, s: Option<Cow<'a, str>>) -> Self::Out {
        Value::String(s.unwrap_or(Cow::Borrowed("")))
    }

    fn new_array(&mut self, _depth: usize) -> Self::Arr {
        self.0.take_array()
    }

    fn push_array(&mut self, _depth: usize, arr: &mut Self::Arr, val: Self::Out) {
        arr.push(val);
    }

    fn finish_array(&mut self, _depth: usize, arr: Self::Arr) -> Self::Out {
        Value::Array(arr)
    }

    fn new_object(&mut self, _depth: usize) -> Self::Obj {
        self.0.take_object()
    }

    fn push_object(
        &mut self,
        _depth: usize,
        obj: &mut Self::Obj,
        key: Option<Cow<'a, str>>,
        val: Self::Out,
    ) {
        obj.push((key.unwrap_or(Cow::Borrowed("")), val));
    }

    fn finish_object(&mut self, _depth: usize, obj: Self::Obj) -> Self::Out {
        Value::Object(obj)
    }
}

struct SkipBuilder;

impl<'a> ValueBuilder<'a> for SkipBuilder {
    const NEEDS_STRING: bool = false;
    type Out = ();
    type Arr = ();
    type Obj = ();

    fn null(&mut self) {}
    fn boolean(&mut self, _b: bool) {}
    fn number(&mut self, _s: &'a str) {}
    fn string(&mut self, _depth: usize, _s: Option<Cow<'a, str>>) {}
    fn new_array(&mut self, _depth: usize) {}
    fn push_array(&mut self, _depth: usize, (): &mut (), (): ()) {}
    fn finish_array(&mut self, _depth: usize, (): ()) {}
    fn new_object(&mut self, _depth: usize) {}
    fn push_object(&mut self, _depth: usize, (): &mut (), _key: Option<Cow<'a, str>>, (): ()) {}
    fn finish_object(&mut self, _depth: usize, (): ()) {}
}

#[derive(Default)]
enum OptIdent {
    #[default]
    Waiting,
    Reading,
    Done,
}

enum ScanOut<'a> {
    Other,
    ArrayLen(usize),
    Str(Cow<'a, str>),
}

/// Collects table field order, max array lengths, and `opt` identifiers during Pass 0
/// syntax validation so table decoding needs only one subsequent streaming pass.
#[derive(Default)]
struct TableScanBuilder<'a> {
    row_count: usize,
    has_object: bool,
    fields: Vec<ScannedField<'a>>,
    opt_idents: Vec<Cow<'a, str>>,
    seen_opts: BTreeSet<Cow<'a, str>>,
    order: Vec<ScanOrder>,
    in_opt_field: bool,
    in_opt_array: bool,
    opt_ident: OptIdent,
}

impl<'a> TableScanBuilder<'a> {
    fn finish(self, slice: &'a str) -> RawTableScan<'a> {
        RawTableScan {
            slice,
            row_count: self.row_count,
            has_object: self.has_object,
            fields: self.fields,
            opt_idents: self.opt_idents,
            order: self.order,
        }
    }
}

impl<'a> ValueBuilder<'a> for TableScanBuilder<'a> {
    const NEEDS_STRING: bool = false;
    type Out = ScanOut<'a>;
    type Arr = usize;
    type Obj = ();

    fn needs_key(&self, depth: usize) -> bool {
        depth == 2 || (depth == 4 && self.in_opt_array)
    }

    fn needs_str(&self, depth: usize) -> bool {
        depth == 5 && matches!(self.opt_ident, OptIdent::Reading)
    }

    fn before_field(&mut self, depth: usize, key: Option<&str>) {
        if depth == 2 {
            self.in_opt_field = key == Some("opt");
        } else if depth == 4
            && self.in_opt_array
            && matches!(self.opt_ident, OptIdent::Waiting)
            && key == Some("identifier")
        {
            self.opt_ident = OptIdent::Reading;
        }
    }

    fn null(&mut self) -> Self::Out {
        ScanOut::Other
    }

    fn boolean(&mut self, _b: bool) -> Self::Out {
        ScanOut::Other
    }

    fn number(&mut self, _s: &'a str) -> Self::Out {
        ScanOut::Other
    }

    fn string(&mut self, _depth: usize, s: Option<Cow<'a, str>>) -> Self::Out {
        s.map_or(ScanOut::Other, ScanOut::Str)
    }

    fn new_array(&mut self, depth: usize) -> Self::Arr {
        if depth == 3 && self.in_opt_field {
            self.in_opt_array = true;
        }
        0
    }

    fn push_array(&mut self, _depth: usize, count: &mut Self::Arr, _val: Self::Out) {
        *count += 1;
    }

    fn finish_array(&mut self, depth: usize, count: Self::Arr) -> Self::Out {
        if depth == 1 {
            self.row_count = count;
            ScanOut::Other
        } else if depth == 3 {
            self.in_opt_array = false;
            ScanOut::ArrayLen(count)
        } else {
            ScanOut::Other
        }
    }

    fn new_object(&mut self, depth: usize) {
        if depth == 2 {
            self.has_object = true;
        } else if depth == 4 && self.in_opt_array {
            self.opt_ident = OptIdent::Waiting;
        }
    }

    fn push_object(
        &mut self,
        depth: usize,
        (): &mut (),
        key: Option<Cow<'a, str>>,
        val: Self::Out,
    ) {
        if depth == 2 {
            self.in_opt_field = false;
            let key = key.unwrap_or(Cow::Borrowed(""));
            let arr_len = match val {
                ScanOut::ArrayLen(len) => Some(len),
                _ => None,
            };
            if let Some((idx, field)) = self
                .fields
                .iter_mut()
                .enumerate()
                .find(|(_, f)| f.key.as_ref() == key.as_ref())
            {
                if let Some(len) = arr_len {
                    if field.max_len.is_none() {
                        self.order.push(ScanOrder::Array(idx));
                    }
                    field.max_len = Some(field.max_len.map_or(len, |m| m.max(len)));
                }
            } else {
                let idx = self.fields.len();
                self.fields.push(ScannedField {
                    key,
                    max_len: arr_len,
                });
                self.order.push(ScanOrder::Field(idx));
                if arr_len.is_some() {
                    self.order.push(ScanOrder::Array(idx));
                }
            }
        } else if depth == 4 && matches!(self.opt_ident, OptIdent::Reading) {
            self.opt_ident = OptIdent::Done;
            if let ScanOut::Str(ident) = val
                && !ident.contains(['\t', '\n', '\r'])
                && !self.seen_opts.contains(ident.as_ref())
            {
                self.seen_opts.insert(ident.clone());
                let idx = self.opt_idents.len();
                self.opt_idents.push(ident);
                self.order.push(ScanOrder::Opt(idx));
            }
        }
    }

    fn finish_object(&mut self, _depth: usize, (): ()) -> Self::Out {
        ScanOut::Other
    }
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

    fn literal<O>(&mut self, word: &str, value: O) -> Result<O, SyntaxError> {
        let rest = self.text.get(self.at..).unwrap_or_default();
        if rest.starts_with(word) {
            self.at += word.len();
            Ok(value)
        } else {
            Err(self.error("invalid literal"))
        }
    }

    fn value<B: ValueBuilder<'a>>(
        &mut self,
        depth: usize,
        builder: &mut B,
    ) -> Result<B::Out, SyntaxError> {
        self.space();
        match self.peek() {
            None => Err(self.error("expected a value")),
            Some(b'n') => self.literal("null", builder.null()),
            Some(b't') => self.literal("true", builder.boolean(true)),
            Some(b'f') => self.literal("false", builder.boolean(false)),
            Some(b'"') => self
                .string(builder.needs_str(depth))
                .map(|s| builder.string(depth, s)),
            Some(b'[' | b'{') if depth >= MAX_DEPTH => Err(self.error("nesting too deep")),
            Some(b'[') => self.array(depth, builder),
            Some(b'{') => self.object(depth, builder),
            Some(_) => {
                let rest = self.text.get(self.at..).unwrap_or_default();
                let len = number_len(rest).ok_or_else(|| self.error("expected a value"))?;
                self.at += len;
                Ok(builder.number(rest.get(..len).unwrap_or_default()))
            }
        }
    }

    fn array<B: ValueBuilder<'a>>(
        &mut self,
        depth: usize,
        builder: &mut B,
    ) -> Result<B::Out, SyntaxError> {
        self.at += 1;
        let mut items = builder.new_array(depth);
        self.space();
        if self.eat(b']') {
            return Ok(builder.finish_array(depth, items));
        }
        loop {
            let val = self.value(depth + 1, builder)?;
            builder.push_array(depth, &mut items, val);
            self.space();
            if self.eat(b']') {
                return Ok(builder.finish_array(depth, items));
            }
            if !self.eat(b',') {
                return Err(self.error("expected `,` or `]`"));
            }
        }
    }

    fn object<B: ValueBuilder<'a>>(
        &mut self,
        depth: usize,
        builder: &mut B,
    ) -> Result<B::Out, SyntaxError> {
        self.at += 1;
        let mut members = builder.new_object(depth);
        self.space();
        if self.eat(b'}') {
            return Ok(builder.finish_object(depth, members));
        }
        loop {
            self.space();
            if self.peek() != Some(b'"') {
                return Err(self.error("expected a member name"));
            }
            let key = self.string(builder.needs_key(depth))?;
            self.space();
            if !self.eat(b':') {
                return Err(self.error("expected `:`"));
            }
            builder.before_field(depth, key.as_deref());
            let val = self.value(depth + 1, builder)?;
            builder.push_object(depth, &mut members, key, val);
            self.space();
            if self.eat(b'}') {
                return Ok(builder.finish_object(depth, members));
            }
            if !self.eat(b',') {
                return Err(self.error("expected `,` or `}`"));
            }
        }
    }

    /// A string, at its opening quote. When `keep` is `false`, validates
    /// escapes without allocating.
    fn string(&mut self, keep: bool) -> Result<Option<Cow<'a, str>>, SyntaxError> {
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
            return Ok(keep.then(|| Cow::Borrowed(self.text.get(start..at).unwrap_or_default())));
        }
        let mut owned = if keep {
            String::from(self.text.get(start..at).unwrap_or_default())
        } else {
            String::new()
        };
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
                    return Ok(keep.then_some(Cow::Owned(owned)));
                }
                '\\' => {
                    let escaped = self.escape(&mut chars)?;
                    if keep {
                        owned.push(escaped);
                    }
                }
                c if u32::from(c) < 0x20 => {
                    return Err(SyntaxError {
                        at: cur,
                        what: "control character in string",
                    });
                }
                c => {
                    if keep {
                        owned.push(c);
                    }
                }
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

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use alloc::vec::Vec;

    use super::{ArrayScanner, ParsePool, Value};

    #[test]
    fn parsed_arrays_and_objects_reuse_recycled_buffers() {
        let mut pool = ParsePool::default();
        pool.recycle(Value::Array(Vec::with_capacity(64)));
        pool.recycle(Value::Object(Vec::with_capacity(64)));
        let mut rows = ArrayScanner::new("[[], {}]");
        assert!(rows.next_elem());
        assert!(matches!(rows.parse_value(&mut pool), Value::Array(a) if a.capacity() >= 64));
        assert!(rows.next_elem());
        assert!(matches!(rows.parse_value(&mut pool), Value::Object(o) if o.capacity() >= 64));
    }
}
