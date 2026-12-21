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

fn is_uri_tail(rest: &str) -> bool {
    let bytes = rest.as_bytes();
    let chars_ok = bytes.iter().enumerate().all(|(i, &b)| match b {
        b'%' => bytes
            .get(i + 1..i + 3)
            .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)),
        // Unreserved, sub-delims, and non-bracket URI delimiters (RFC 3986).
        b => b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/?#".contains(&b),
    });
    chars_ok && rest.matches('#').count() <= 1
}

fn is_authority(authority: &str) -> bool {
    let host_port = match authority.rsplit_once('@') {
        Some((userinfo, hp)) => {
            if !userinfo.bytes().enumerate().all(|(i, b)| match b {
                b'%' => userinfo
                    .as_bytes()
                    .get(i + 1..i + 3)
                    .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)),
                _ => b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:".contains(&b),
            }) {
                return false;
            }
            hp
        }
        None => authority,
    };
    if let Some(ip_rest) = host_port.strip_prefix('[') {
        let Some((ip, after)) = ip_rest.split_once(']') else {
            return false;
        };
        let ip_ok = !ip.is_empty()
            && ip
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b":._~!$&'()*+,;=".contains(&b));
        let port_ok = after.strip_prefix(':').map_or(after.is_empty(), |port| {
            port.bytes().all(|b| b.is_ascii_digit())
        });
        return ip_ok && port_ok;
    }
    let (host, port_ok) = match host_port.split_once(':') {
        Some((h, p)) => (h, p.bytes().all(|b| b.is_ascii_digit())),
        None => (host_port, true),
    };
    port_ok && !host.contains(['[', ']']) && is_uri_tail(host)
}

/// Whether `text` is an RFC 3986 URI: a scheme, `:`, optional authority with
/// `[IP-literal]` / numeric `:port`, and valid URI characters.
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
    if !scheme_ok {
        return false;
    }
    if let Some(after_slashes) = rest.strip_prefix("//") {
        let split_at = after_slashes
            .find(['/', '?', '#'])
            .unwrap_or(after_slashes.len());
        let (authority, tail) = after_slashes.split_at(split_at);
        return is_authority(authority) && is_uri_tail(tail);
    }
    is_uri_tail(rest)
}

/// Whether `text` looks like an e-mail address: `local@domain` with valid
/// hostname labels and at least one dot.
pub(super) fn is_email(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    let printable = |s: &str| s.bytes().all(|b| b.is_ascii_graphic() && b != b'@');
    let label_ok = |s: &str| {
        !s.is_empty()
            && s.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
            && s.bytes().last().is_some_and(|b| b.is_ascii_alphanumeric())
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    !local.is_empty()
        && printable(local)
        && printable(domain)
        && domain.contains('.')
        && domain.split('.').all(label_ok)
}

fn is_neg_zero(value: &str) -> bool {
    value
        .strip_prefix('-')
        .is_some_and(|rest| digits(rest) && rest.bytes().all(|b| b == b'0'))
}

/// Whether a study-variable value matches its group's datatype.
pub(super) fn matches_datatype(datatype: Datatype, value: &str) -> bool {
    match datatype {
        Datatype::String => true,
        Datatype::AnyUri => {
            if value.contains("://") {
                is_uri(value)
            } else {
                !value.is_empty() && is_uri_tail(value)
            }
        }
        Datatype::Integer => signed_digits(value),
        Datatype::Decimal => Decimal::parse(value).is_ok_and(|d| d.kind() == DecimalKind::Decimal),
        Datatype::Boolean => matches!(value, "true" | "false" | "1" | "0"),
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
        "byte" => value.parse::<i8>().is_ok(),
        "short" => value.parse::<i16>().is_ok(),
        "int" => value.parse::<i32>().is_ok(),
        "long" => value.parse::<i64>().is_ok(),
        "unsignedByte" => value.parse::<u8>().is_ok() || is_neg_zero(value),
        "unsignedShort" => value.parse::<u16>().is_ok() || is_neg_zero(value),
        "unsignedInt" => value.parse::<u32>().is_ok() || is_neg_zero(value),
        "unsignedLong" => value.parse::<u64>().is_ok() || is_neg_zero(value),
        "integer" => signed_digits(value),
        "nonNegativeInteger" => {
            digits(value.strip_prefix('+').unwrap_or(value)) || is_neg_zero(value)
        }
        "positiveInteger" => is_positive_digits(value.strip_prefix('+').unwrap_or(value)),
        "negativeInteger" => value.strip_prefix('-').is_some_and(is_positive_digits),
        "nonPositiveInteger" => {
            let trimmed = value.strip_prefix('+').unwrap_or(value);
            value.strip_prefix('-').is_some_and(digits)
                || (digits(trimmed) && trimmed.bytes().all(|b| b == b'0'))
        }
        "decimal" => Decimal::parse(value).is_ok_and(|d| d.kind() == DecimalKind::Decimal),
        "float" | "double" => {
            matches!(value, "NaN" | "INF" | "-INF" | "+INF")
                || Decimal::parse(value).is_ok_and(|d| {
                    matches!(d.kind(), DecimalKind::Decimal | DecimalKind::Scientific)
                })
        }
        "boolean" => matches!(value, "true" | "false" | "1" | "0"),
        "date" => is_date(value),
        "time" => is_time(value),
        "dateTime" => value
            .split_once('T')
            .is_some_and(|(date, time)| is_date(date) && is_time(time)),
        "anyURI" => matches_datatype(Datatype::AnyUri, value),
        // `string` and other unenumerated datatypes: not checked.
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::{is_email, is_orcid, is_uri, matches_datatype, xsd_matches};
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
            (Datatype::Boolean, "false", true),
            (Datatype::Boolean, "1", true),
            (Datatype::Boolean, "0", true),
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
            ("date", "2025-02-29", Some(false)),
            ("date", "2024-02-29", Some(true)),
            ("time", "09:45:30Z", Some(true)),
            ("time", "25:00:00", Some(false)),
            ("dateTime", "2025-03-14T09:45:30Z", Some(true)),
            ("dateTime", "2025-03-14Tbad", Some(false)),
            ("dateTime", "badT12:00:00Z", Some(false)),
            ("dateTime", "2025-03-14 09:45:30", Some(false)),
            ("anyURI", "https://example.org/a", Some(true)),
            ("anyURI", "not a uri", Some(false)),
            ("byte", "-128", Some(true)),
            ("byte", "128", Some(false)),
            ("unsignedByte", "255", Some(true)),
            ("unsignedShort", "65535", Some(true)),
            ("unsignedLong", "18446744073709551615", Some(true)),
            ("negativeInteger", "-1", Some(true)),
            ("negativeInteger", "0", Some(false)),
            ("nonNegativeInteger", "-0", Some(true)),
            ("nonPositiveInteger", "0", Some(true)),
            ("nonPositiveInteger", "+0", Some(true)),
            ("nonPositiveInteger", "-0", Some(true)),
            ("nonPositiveInteger", "-42", Some(true)),
            ("nonPositiveInteger", "1", Some(false)),
            ("unsignedByte", "-0", Some(true)),
            ("unsignedShort", "-0", Some(true)),
            ("unsignedInt", "-0", Some(true)),
            ("unsignedLong", "-0", Some(true)),
        ];
        for (kind, value, expected) in cases {
            assert_eq!(xsd_matches(kind, value), expected, "{kind} {value}");
        }
        assert!(is_uri("http://[::1]:8080/path?x=1#frag"));
        assert!(is_uri("https://user%20name:pw@example.org/p"));
        assert!(!is_uri("https://bad%ZZ@example.org/p"));
        assert!(!is_uri("http://example.org:abc/path"));
        assert!(!is_uri("http://example.org/a[1]"));
        assert!(!is_uri("http://[::1/path"));
        assert!(!is_uri("http://[]/path"));
        assert!(!is_uri("http://[::1 bad]/path"));
        assert!(!is_uri("http://[::1]:abc/path"));
        assert!(!is_uri("http://[]:80/path"));
        assert!(is_email("a@example.org"));
        assert!(!is_email("a@b..c"));
        assert!(!is_email("a@-b.c"));
    }
}
