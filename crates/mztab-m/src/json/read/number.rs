//! Plain decimal expansion and integer extraction for JSON numeric lexemes.

use alloc::borrow::Cow;
use alloc::format;
use alloc::string::{String, ToString as _};
use core::num::NonZeroU32;

const MAX_EXPONENT_EXPANSION: i64 = 1000;

/// Converts a JSON number with an integer value (`1e1`, `1.0`, `1.50e1`) to its integer string.
pub(super) fn plain_int(lexeme: &str) -> Option<String> {
    let p = plain(lexeme);
    if p.contains(['e', 'E']) {
        return None;
    }
    let int = if let Some((int, frac)) = p.split_once('.') {
        if !frac.bytes().all(|b| b == b'0') {
            return None;
        }
        int
    } else {
        p.as_ref()
    };
    Some(if int == "-0" {
        "0".to_string()
    } else {
        int.to_string()
    })
}

/// Parses a JSON number as a positive `NonZeroU32` (accepting `1.0`, `1e1`, `1.50e1`).
pub(super) fn parse_positive_int(lexeme: &str) -> Option<NonZeroU32> {
    let int = plain_int(lexeme)?;
    int.parse::<u32>().ok().and_then(NonZeroU32::new)
}

/// A JSON number in plain decimal notation (`mzTab` forbids exponents): `1.5e3` -> `1500`.
pub(super) fn plain(lexeme: &str) -> Cow<'_, str> {
    let Some((mantissa, exponent)) = lexeme.split_once(['e', 'E']) else {
        return Cow::Borrowed(lexeme);
    };
    let (sign, mantissa) = mantissa
        .strip_prefix('-')
        .map_or(("", mantissa), |m| ("-", m));
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{int}{frac}");
    if digits.bytes().all(|b| b == b'0') {
        return Cow::Owned(format!("{sign}0"));
    }
    let Ok(exponent) = exponent.parse::<i64>() else {
        return Cow::Borrowed(lexeme);
    };
    let point = i64::try_from(int.len())
        .unwrap_or(i64::MAX)
        .saturating_add(exponent);
    let len = i64::try_from(digits.len()).unwrap_or(i64::MAX);
    if point < -MAX_EXPONENT_EXPANSION || point.saturating_sub(len) > MAX_EXPONENT_EXPANSION {
        return Cow::Borrowed(lexeme);
    }
    let (int, frac) = if point <= 0 {
        let zeros = "0".repeat(usize::try_from(-point).unwrap_or(0));
        ("0".to_string(), format!("{zeros}{digits}"))
    } else if point >= len {
        let zeros = "0".repeat(usize::try_from(point - len).unwrap_or(0));
        (format!("{digits}{zeros}"), String::new())
    } else {
        let at = usize::try_from(point).unwrap_or(0);
        let (i, f) = digits.split_at(at);
        (i.to_string(), f.to_string())
    };
    let int = int.trim_start_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    if frac.is_empty() {
        Cow::Owned(format!("{sign}{int}"))
    } else {
        Cow::Owned(format!("{sign}{int}.{frac}"))
    }
}
