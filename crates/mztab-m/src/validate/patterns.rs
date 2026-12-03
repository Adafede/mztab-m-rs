//! Format predicates shared across structural and semantic validators.

mod ms;
mod temporal;

use crate::param::Param;
use crate::value::decimal::{Decimal, DecimalKind};
use crate::vocab::field::Datatype;

pub(super) use ms::{is_adduct, native_id_ok};
pub(super) use temporal::{is_date, is_time};

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_positive_digits(s: &str) -> bool {
    digits(s) && s.bytes().any(|b| (b'1'..=b'9').contains(&b))
}

fn signed_digits(s: &str) -> bool {
    digits(s.strip_prefix(['-', '+']).unwrap_or(s))
}

/// Whether `text` matches `^[0-9]{4}-[0-9]{4}-[0-9]{4}-[0-9]{3}[0-9X]$` and
/// passes the ISO 7064 Mod 11-2 check digit.
pub(super) fn is_orcid(text: &str) -> bool {
    let bytes = text.as_bytes();
    let Some((&last, body)) = bytes.split_last() else {
        return false;
    };
    let format_ok = body.len() == 18
        && (last.is_ascii_digit() || last == b'X')
        && body.iter().enumerate().all(|(i, &b)| match i {
            4 | 9 | 14 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    if !format_ok {
        return false;
    }
    let mut total = 0_u8;
    for &b in body {
        if b == b'-' {
            continue;
        }
        total = ((total + (b - b'0')) * 2) % 11;
    }
    let expected = match (12 - total) % 11 {
        10 => b'X',
        digit => b'0' + digit,
    };
    last == expected
}

fn is_uri_chars(rest: &str) -> bool {
    let bytes = rest.as_bytes();
    let chars_ok = bytes.iter().enumerate().all(|(i, &b)| match b {
        b'%' => bytes
            .get(i + 1..i + 3)
            .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)),
        // Unreserved, sub-delims and the delimiters of the URI syntax.
        b => b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/?#[]".contains(&b),
    });
    chars_ok && rest.matches('#').count() <= 1
}

/// Whether `text` is an RFC 3986 URI: a scheme, `:`, then only characters
/// RFC 3986 allows (a `%` only before two hex digits, at most one `#`).
pub(super) fn is_uri(text: &str) -> bool {
    let Some((scheme, rest)) = text.split_once(':') else {
        return false;
    };
    let scheme_ok = scheme
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
    scheme_ok && is_uri_chars(rest)
}

/// Whether `text` looks like an e-mail address: `local@domain`, with a dot
/// inside the domain and no spaces.
pub(super) fn is_email(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    let printable = |s: &str| s.bytes().all(|b| b.is_ascii_graphic() && b != b'@');
    !local.is_empty()
        && printable(local)
        && printable(domain)
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

/// Whether a study-variable value matches its group's datatype.
pub(super) fn matches_datatype(datatype: Datatype, value: &str) -> bool {
    match datatype {
        Datatype::String => true,
        Datatype::AnyUri => !value.is_empty() && is_uri_chars(value),
        Datatype::Integer => signed_digits(value),
        Datatype::Decimal => Decimal::parse(value).is_ok_and(|d| d.kind() == DecimalKind::Decimal),
        Datatype::Boolean => matches!(value, "true" | "false"),
        Datatype::Date => is_date(value),
        Datatype::Time => is_time(value),
        Datatype::DateTime => value
            .split_once('T')
            .is_some_and(|(date, time)| is_date(date) && is_time(time)),
        Datatype::Parameter => Param::parse(value).is_ok(),
    }
}

/// Whether `value` is a lexical value of XML Schema type `kind` (by local
/// name); `None` for a type not checked.
pub(super) fn xsd_matches(kind: &str, value: &str) -> Option<bool> {
    Some(match kind {
        "short" => value.parse::<i16>().is_ok(),
        "int" => value.parse::<i32>().is_ok(),
        "long" => value.parse::<i64>().is_ok(),
        "unsignedInt" => value.parse::<u32>().is_ok(),
        "integer" => signed_digits(value),
        "nonNegativeInteger" => digits(value.strip_prefix('+').unwrap_or(value)),
        "positiveInteger" => is_positive_digits(value.strip_prefix('+').unwrap_or(value)),
        "decimal" => Decimal::parse(value).is_ok_and(|d| d.kind() == DecimalKind::Decimal),
        "float" | "double" => {
            matches!(value, "NaN" | "INF" | "-INF" | "+INF")
                || Decimal::parse(value).is_ok_and(|d| {
                    matches!(d.kind(), DecimalKind::Decimal | DecimalKind::Scientific)
                })
        }
        "boolean" => matches!(value, "true" | "false" | "1" | "0"),
        // `string`, `anyURI`, dates and the rest: not checked.
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::{is_orcid, matches_datatype, xsd_matches};
    use crate::vocab::field::Datatype;

    #[test]
    fn orcid_checks() {
        for good in [
            "0000-0001-5109-3700",
            "0000-0002-1825-0097",
            "0000-0002-1694-233X",
        ] {
            assert!(is_orcid(good), "{good}");
        }
        for bad in [
            "",
            "0000-0002-1825-00",
            "0000-0001-5109-3700X",
            "0000000000000000001",
            "0000-0002-1825-009X",
            "0000-0002-1825-0098",
            "0000-0002-1694-2330",
            "0000-0002-1825-009x",
            "000000021825-0097",
            "https://orcid.org/0000-0002-1825-0097",
        ] {
            assert!(!is_orcid(bad), "{bad}");
        }
    }

    #[test]
    fn datatypes() {
        let cases = [
            (Datatype::String, "anything", true),
            (Datatype::AnyUri, "x", true),
            (Datatype::AnyUri, "https://example.org/a%20b#c", true),
            (Datatype::AnyUri, "not a uri", false),
            (Datatype::AnyUri, "a%zz", false),
            (Datatype::AnyUri, "", false),
            (Datatype::Integer, "-12", true),
            (Datatype::Integer, "+12", true),
            (
                Datatype::Integer,
                "1234567890123456789012345678901234567890",
                true,
            ),
            (Datatype::Integer, "+", false),
            (Datatype::Integer, "1.0", false),
            (Datatype::Decimal, "1.5", true),
            (Datatype::Decimal, "NaN", false),
            (Datatype::Decimal, "1e5", false),
            (Datatype::Boolean, "true", true),
            (Datatype::Boolean, "TRUE", false),
            (Datatype::Date, "2025-03-14", true),
            (Datatype::Time, "09:45:30Z", true),
            (Datatype::DateTime, "2025-03-14T09:45:30", true),
            (Datatype::DateTime, "2025-03-14 09:45:30", false),
            (Datatype::Parameter, "[,,Male,]", true),
            (Datatype::Parameter, "Male", false),
        ];
        for (datatype, value, expected) in cases {
            assert_eq!(
                matches_datatype(datatype, value),
                expected,
                "{datatype} {value}"
            );
        }
    }

    #[test]
    fn xml_schema_types() {
        let cases = [
            ("int", "-3", Some(true)),
            ("int", "99999999999999", Some(false)),
            ("short", "32767", Some(true)),
            ("short", "32768", Some(false)),
            ("long", "-9223372036854775808", Some(true)),
            ("unsignedInt", "4294967295", Some(true)),
            ("unsignedInt", "-1", Some(false)),
            ("integer", "x", Some(false)),
            ("integer", "999999999999999999999999999999", Some(true)),
            ("nonNegativeInteger", "+0", Some(true)),
            ("nonNegativeInteger", "-1", Some(false)),
            ("positiveInteger", "0", Some(false)),
            ("positiveInteger", "07", Some(true)),
            ("double", "1.5e3", Some(true)),
            ("double", "inf", Some(false)),
            ("double", "Infinity", Some(false)),
            ("float", "INF", Some(true)),
            ("decimal", "1.5", Some(true)),
            ("decimal", "1.5e3", Some(false)),
            ("decimal", "NaN", Some(false)),
            ("decimal", "INF", Some(false)),
            ("decimal", "one", Some(false)),
            ("boolean", "1", Some(true)),
            ("boolean", "yes", Some(false)),
            ("string", "anything", None),
            ("QName", "x", None),
        ];
        for (kind, value, expected) in cases {
            assert_eq!(xsd_matches(kind, value), expected, "{kind} {value}");
        }
    }
}
