//! Lexical [`Decimal`] numbers preserving exact source representation.

use alloc::borrow::Cow;
use alloc::string::ToString as _;
use core::fmt;

/// How a [`Decimal`] lexeme relates to the mzTab number grammar.
///
/// SPEC §5.7: numbers MUST be `xs:decimal`, or the literal `NaN`.
/// "Scientific notation and infinity is explicitly not supported." The reader
/// still keeps the two non-conforming forms, because they are common in real
/// files (DECISIONS D-021); the validator reports them.
///
/// # Examples
///
/// ```
/// use mztab_m::{Decimal, DecimalKind};
///
/// assert_eq!(Decimal::parse("-0.5")?.kind(), DecimalKind::Decimal);
/// assert_eq!(Decimal::parse("NaN")?.kind(), DecimalKind::NaN);
/// assert_eq!(Decimal::parse("1E+03")?.kind(), DecimalKind::Scientific);
/// assert_eq!(Decimal::parse("-INF")?.kind(), DecimalKind::Infinity);
/// # Ok::<(), mztab_m::NumberError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DecimalKind {
    /// An `xs:decimal`: `[+-]?(digits[.digits?] | .digits)`. Conforming.
    Decimal,
    /// The literal `NaN`, for incalculable numbers. Conforming.
    NaN,
    /// A decimal mantissa with an `e`/`E` exponent. **Not** conforming.
    Scientific,
    /// `INF` or `Infinity`, optionally signed. **Not** conforming.
    Infinity,
}

impl DecimalKind {
    /// Whether this form is allowed by SPEC §5.7.
    ///
    /// # Examples
    ///
    /// ```
    /// use mztab_m::DecimalKind;
    ///
    /// assert!(DecimalKind::NaN.is_conforming());
    /// assert!(!DecimalKind::Scientific.is_conforming());
    /// ```
    #[must_use]
    pub const fn is_conforming(self) -> bool {
        matches!(self, Self::Decimal | Self::NaN)
    }
}

/// Why a string is not a number.
///
/// # Examples
///
/// ```
/// use mztab_m::{Decimal, NumberError};
///
/// assert_eq!(Decimal::parse("1,5"), Err(NumberError { offset: 1 }));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NumberError {
    /// Byte offset of the first character that does not fit the grammar. It
    /// equals the length of the input when the input ends too early.
    pub offset: usize,
}

impl fmt::Display for NumberError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not a number (unexpected input at byte {})", self.offset)
    }
}

impl core::error::Error for NumberError {}

/// A number cell, kept as its original lexeme.
///
/// The lexeme is never reformatted, so `1.50` is written back as `1.50`. This
/// is what makes `write(read(f)) == f` possible without float-formatting
/// drift. Equality and hashing are **lexical**: `1.5 != 1.50`. Use
/// [`Decimal::to_f64`] to compare numerically.
///
/// # Examples
///
/// ```
/// use mztab_m::Decimal;
///
/// let a = Decimal::parse("1.50")?;
/// let b = Decimal::parse("1.5")?;
/// assert_ne!(a, b);
/// assert_eq!(a.to_f64(), b.to_f64());
/// assert_eq!(a.to_string(), "1.50");
/// # Ok::<(), mztab_m::NumberError>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Decimal<'a> {
    lexeme: Cow<'a, str>,
    kind: DecimalKind,
}

impl<'a> Decimal<'a> {
    /// Parses a number lexeme without copying it.
    ///
    /// Accepted: `xs:decimal`, `NaN`, scientific notation, and signed `INF` /
    /// `Infinity`. The last two are kept but marked non-conforming (see
    /// [`DecimalKind`]). Leading or trailing whitespace is not accepted.
    ///
    /// # Errors
    ///
    /// Returns a [`NumberError`] with the offset of the first bad character.
    pub fn parse(lexeme: &'a str) -> Result<Self, NumberError> {
        let kind = classify(lexeme)?;
        Ok(Self {
            lexeme: Cow::Borrowed(lexeme),
            kind,
        })
    }

    /// Builds a conforming decimal from a finite `f64`, or `NaN`.
    ///
    /// The lexeme is the shortest decimal that reads back as the same `f64`,
    /// never in scientific notation. Returns `None` for infinities, which
    /// mzTab cannot encode.
    ///
    /// # Examples
    ///
    /// ```
    /// use mztab_m::{Decimal, DecimalKind};
    ///
    /// assert_eq!(Decimal::from_f64(0.1).map(|d| d.to_string()), Some("0.1".to_owned()));
    /// assert_eq!(Decimal::from_f64(1e21).map(|d| d.kind()), Some(DecimalKind::Decimal));
    /// assert_eq!(Decimal::from_f64(f64::NAN).map(|d| d.to_string()), Some("NaN".to_owned()));
    /// assert_eq!(Decimal::from_f64(f64::INFINITY), None);
    /// ```
    #[must_use]
    pub fn from_f64(value: f64) -> Option<Decimal<'static>> {
        if value.is_nan() {
            return Some(Decimal {
                lexeme: Cow::Borrowed("NaN"),
                kind: DecimalKind::NaN,
            });
        }
        value.is_finite().then(|| Decimal {
            lexeme: Cow::Owned(value.to_string()),
            kind: DecimalKind::Decimal,
        })
    }

    /// The original lexeme.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.lexeme
    }

    pub(crate) fn into_static(self) -> Decimal<'static> {
        let lexeme = if self.kind == DecimalKind::NaN {
            Cow::Borrowed("NaN")
        } else {
            Cow::Owned(self.lexeme.into_owned())
        };
        Decimal {
            lexeme,
            kind: self.kind,
        }
    }

    /// Which form the lexeme takes.
    #[must_use]
    pub const fn kind(&self) -> DecimalKind {
        self.kind
    }

    /// The value as the nearest `f64`. Lexemes beyond the `f64` range
    /// round to an infinity or to zero; see [`Self::to_finite_f64`] to reject
    /// `NaN`, infinities, and overflows.
    ///
    /// # Examples
    ///
    /// ```
    /// use mztab_m::Decimal;
    ///
    /// assert_eq!(Decimal::parse("-.25")?.to_f64(), -0.25);
    /// assert_eq!(Decimal::parse("1E+03")?.to_f64(), 1000.0);
    /// assert!(Decimal::parse("NaN")?.to_f64().is_nan());
    /// assert_eq!(Decimal::parse("-Infinity")?.to_f64(), f64::NEG_INFINITY);
    /// # Ok::<(), mztab_m::NumberError>(())
    /// ```
    #[must_use]
    pub fn to_f64(&self) -> f64 {
        // Every lexeme `classify` accepts is also accepted by core's float
        // parser (which is case-insensitive for `inf`, `infinity` and `nan`).
        self.lexeme.parse().unwrap_or(f64::NAN)
    }

    /// The value as a finite `f64`, or `None` for `NaN`, infinities, and
    /// lexemes that overflow `f64`.
    ///
    /// ```
    /// use mztab_m::Decimal;
    ///
    /// assert_eq!(Decimal::parse("12.5")?.to_finite_f64(), Some(12.5));
    /// assert_eq!(Decimal::parse("NaN")?.to_finite_f64(), None);
    /// assert_eq!(Decimal::parse("INF")?.to_finite_f64(), None);
    /// assert_eq!(Decimal::parse("1e309")?.to_finite_f64(), None);
    /// # Ok::<(), mztab_m::NumberError>(())
    /// ```
    #[must_use]
    pub fn to_finite_f64(&self) -> Option<f64> {
        matches!(self.kind, DecimalKind::Decimal | DecimalKind::Scientific)
            .then(|| self.to_f64())
            .filter(|v| v.is_finite())
    }

    /// Exact lexical check for a strictly positive plain decimal (`> 0`).
    pub(crate) fn is_strictly_positive(&self) -> bool {
        if self.kind != DecimalKind::Decimal {
            return false;
        }
        let s = self.lexeme.as_ref();
        if s.starts_with('-') {
            return false;
        }
        let rest = s.strip_prefix('+').unwrap_or(s);
        rest.bytes().any(|b| (b'1'..=b'9').contains(&b))
    }

    /// Exact lexical comparison of two plain decimals, normalizing `-0`, `+0`, and `0.0`.
    pub(crate) fn cmp_decimal(&self, other: &Self) -> Option<core::cmp::Ordering> {
        if self.kind != DecimalKind::Decimal || other.kind != DecimalKind::Decimal {
            return None;
        }
        let (a_neg, a_int, a_frac) = decimal_parts(&self.lexeme);
        let (b_neg, b_int, b_frac) = decimal_parts(&other.lexeme);
        Some(match (a_neg, b_neg) {
            (true, false) => core::cmp::Ordering::Less,
            (false, true) => core::cmp::Ordering::Greater,
            (neg, _) => {
                let mag = a_int
                    .len()
                    .cmp(&b_int.len())
                    .then_with(|| a_int.cmp(b_int))
                    .then_with(|| a_frac.cmp(b_frac));
                if neg { mag.reverse() } else { mag }
            }
        })
    }
}

fn decimal_parts(s: &str) -> (bool, &[u8], &[u8]) {
    let (neg, unsigned) = match s.as_bytes().split_first() {
        Some((b'-', rest)) => (true, rest),
        Some((b'+', rest)) => (false, rest),
        _ => (false, s.as_bytes()),
    };
    let (int_raw, frac_raw) =
        unsigned
            .iter()
            .position(|&b| b == b'.')
            .map_or((unsigned, &[][..]), |dot| {
                (
                    unsigned.get(..dot).unwrap_or_default(),
                    unsigned.get(dot + 1..).unwrap_or_default(),
                )
            });
    let int_start = int_raw
        .iter()
        .position(|&b| b != b'0')
        .unwrap_or(int_raw.len());
    let int = int_raw.get(int_start..).unwrap_or_default();
    let frac_end = frac_raw
        .iter()
        .rposition(|&b| b != b'0')
        .map_or(0, |i| i + 1);
    let frac = frac_raw.get(..frac_end).unwrap_or_default();
    let is_neg = neg && !(int.is_empty() && frac.is_empty());
    (is_neg, int, frac)
}

impl fmt::Display for Decimal<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.lexeme)
    }
}

/// Classifies a number lexeme, or locates the first byte that breaks it.
fn classify(s: &str) -> Result<DecimalKind, NumberError> {
    if s == "NaN" {
        return Ok(DecimalKind::NaN);
    }
    let unsigned = s.strip_prefix(['+', '-']).unwrap_or(s);
    if unsigned == "INF" || unsigned == "Infinity" {
        return Ok(DecimalKind::Infinity);
    }
    let sign = s.len() - unsigned.len();
    let mut rest = unsigned.as_bytes();
    let int_digits = count_digits(rest);
    rest = rest.get(int_digits..).unwrap_or(&[]);
    let mut frac_digits = 0;
    let mut dot = 0;
    if let Some((&b'.', after)) = rest.split_first() {
        dot = 1;
        frac_digits = count_digits(after);
        rest = after.get(frac_digits..).unwrap_or(&[]);
    }
    let pos = sign + int_digits + dot + frac_digits;
    if int_digits + frac_digits == 0 {
        return Err(NumberError { offset: pos });
    }
    let Some((&exp_char, after_exp)) = rest.split_first() else {
        return Ok(DecimalKind::Decimal);
    };
    if !matches!(exp_char, b'e' | b'E') {
        return Err(NumberError { offset: pos });
    }
    let after_sign = match after_exp.first() {
        Some(b'+' | b'-') => after_exp.get(1..).unwrap_or(&[]),
        _ => after_exp,
    };
    let exp_sign = after_exp.len() - after_sign.len();
    let exp_digits = count_digits(after_sign);
    if exp_digits == 0 || exp_digits != after_sign.len() {
        return Err(NumberError {
            offset: pos + 1 + exp_sign + exp_digits,
        });
    }
    Ok(DecimalKind::Scientific)
}

fn count_digits(bytes: &[u8]) -> usize {
    bytes.iter().take_while(|b| b.is_ascii_digit()).count()
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::{Decimal, DecimalKind, NumberError, classify};
    use alloc::string::ToString as _;

    #[test]
    fn classify_accepts_xs_decimal() {
        for ok in ["0", "-0", "+1", "1.", ".5", "-.5", "12.340", "007"] {
            assert_eq!(classify(ok), Ok(DecimalKind::Decimal), "{ok}");
        }
    }

    #[test]
    fn classify_marks_nonconforming_forms() {
        for sci in ["1e5", "1E+03", "-9.4E-05", ".5e0", "1.e-1"] {
            assert_eq!(classify(sci), Ok(DecimalKind::Scientific), "{sci}");
        }
        for inf in ["INF", "-INF", "+INF", "Infinity", "-Infinity"] {
            assert_eq!(classify(inf), Ok(DecimalKind::Infinity), "{inf}");
        }
        assert_eq!(classify("NaN"), Ok(DecimalKind::NaN), "NaN");
    }

    #[test]
    fn classify_locates_errors() {
        let cases = [
            ("", 0),
            ("-", 1),
            (".", 1),
            ("+.", 2),
            ("1,5", 1),
            (" 1", 0),
            ("1 ", 1),
            ("1e", 2),
            ("1e+", 3),
            ("1e5x", 3),
            ("e5", 0),
            ("nan", 0),
            ("-NaN", 1),
            ("inf", 0),
            ("0x1p3", 1),
            ("1.2.3", 3),
            ("١", 0),
        ];
        for (input, offset) in cases {
            assert_eq!(classify(input), Err(NumberError { offset }), "{input:?}");
        }
    }

    #[test]
    fn decimal_keeps_lexeme_and_converts() {
        let d = Decimal::parse("+001.500").expect("valid fixture");
        assert_eq!(d.as_str(), "+001.500", "lexeme kept");
        assert_eq!(d.to_string(), "+001.500", "display is the lexeme");
        assert!((d.to_f64() - 1.5).abs() < f64::EPSILON, "value");
        assert_eq!(d.kind(), DecimalKind::Decimal, "kind");
        assert!(d.kind().is_conforming(), "conforming");
        assert!(!DecimalKind::Infinity.is_conforming(), "infinity");
        assert!(DecimalKind::Decimal.is_conforming(), "decimal");
        assert_eq!(
            NumberError { offset: 2 }.to_string(),
            "not a number (unexpected input at byte 2)",
            "msg"
        );
    }

    #[test]
    fn decimal_from_f64_round_trips() {
        for v in [0.0, -0.0, 1.5, -1234.5678, 1e-7, 1e300, f64::MIN_POSITIVE] {
            let d = Decimal::from_f64(v).expect("valid fixture");
            assert_eq!(d.kind(), DecimalKind::Decimal, "{v} is xs:decimal");
            assert_eq!(
                classify(d.as_str()),
                Ok(DecimalKind::Decimal),
                "{v} re-classifies"
            );
            assert_eq!(d.to_f64().to_bits(), v.to_bits(), "{v} round-trips");
        }
        assert_eq!(Decimal::from_f64(f64::NEG_INFINITY), None, "-inf");
        let nan = Decimal::from_f64(f64::NAN).expect("valid fixture");
        assert_eq!((nan.as_str(), nan.kind()), ("NaN", DecimalKind::NaN), "nan");
    }

    #[test]
    fn decimal_finite_positive_and_cmp() {
        use core::cmp::Ordering;

        assert_eq!(
            Decimal::parse("12.5").expect("d").to_finite_f64(),
            Some(12.5)
        );
        assert_eq!(Decimal::parse("NaN").expect("d").to_finite_f64(), None);
        assert_eq!(Decimal::parse("INF").expect("d").to_finite_f64(), None);
        assert_eq!(Decimal::parse("1e309").expect("d").to_finite_f64(), None);
        let huge = alloc::format!("1{}", "0".repeat(310));
        assert_eq!(Decimal::parse(&huge).expect("d").to_finite_f64(), None);

        for pos in ["0.0001", "+1", "10", "0.00000000000000000000000001"] {
            assert!(
                Decimal::parse(pos).expect("d").is_strictly_positive(),
                "{pos}"
            );
        }
        for non_pos in ["0", "-0", "+0.0", "-1.5", "NaN", "INF", "1e5"] {
            assert!(
                !Decimal::parse(non_pos).expect("d").is_strictly_positive(),
                "{non_pos}"
            );
        }

        let cmp = |a: &str, b: &str| {
            Decimal::parse(a)
                .expect("a")
                .cmp_decimal(&Decimal::parse(b).expect("b"))
        };
        assert_eq!(cmp("-0", "+0.00"), Some(Ordering::Equal));
        assert_eq!(cmp("1.20", "1.2"), Some(Ordering::Equal));
        assert_eq!(cmp("1.25", "1.2"), Some(Ordering::Greater));
        assert_eq!(cmp("10", "2"), Some(Ordering::Greater));
        assert_eq!(cmp("-1", "0"), Some(Ordering::Less));
        assert_eq!(cmp("0", "-1"), Some(Ordering::Greater));
        assert_eq!(cmp("-10", "-2"), Some(Ordering::Less));
        assert_eq!(cmp("-2", "-10"), Some(Ordering::Greater));
        assert_eq!(cmp("NaN", "1"), None);
        assert_eq!(cmp("1", "1e2"), None);
    }
}
