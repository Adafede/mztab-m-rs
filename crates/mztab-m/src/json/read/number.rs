//! Plain decimal expansion and integer extraction for JSON numeric lexemes.

use alloc::borrow::Cow;
use alloc::string::{String, ToString as _};
use core::num::NonZeroU32;

const MAX_EXPONENT_EXPANSION: i64 = 1000;

/// Extracts an integer string from an already-expanded decimal lexeme (`1.0` -> `1`, `-0` -> `0`).
pub(super) fn plain_int_of(expanded: &str) -> Option<String> {
    if expanded.contains(['e', 'E']) {
        return None;
    }
    let int = if let Some((int, frac)) = expanded.split_once('.') {
        if !frac.bytes().all(|b| b == b'0') {
            return None;
        }
        int
    } else {
        expanded
    };
    Some(if int == "-0" {
        "0".to_string()
    } else {
        int.to_string()
    })
}

/// Converts a JSON number with an integer value (`1e1`, `1.0`, `1.50e1`) to its integer string.
pub(super) fn plain_int(lexeme: &str) -> Option<String> {
    let p = plain(lexeme);
    plain_int_of(&p)
}

/// Parses a JSON number as a positive `NonZeroU32` (accepting `1.0`, `1e1`, `1.50e1`).
pub(super) fn parse_positive_int(lexeme: &str) -> Option<NonZeroU32> {
    if !lexeme.contains(['.', 'e', 'E', '-']) {
        return lexeme.parse::<u32>().ok().and_then(NonZeroU32::new);
    }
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
    let total = int.len() + frac.len();
    if int.bytes().chain(frac.bytes()).all(|b| b == b'0') {
        let mut out = String::with_capacity(sign.len() + 1);
        out.push_str(sign);
        out.push('0');
        return Cow::Owned(out);
    }
    let Ok(exponent) = exponent.parse::<i64>() else {
        return Cow::Borrowed(lexeme);
    };
    let point = i64::try_from(int.len())
        .unwrap_or(i64::MAX)
        .saturating_add(exponent);
    let len = i64::try_from(total).unwrap_or(i64::MAX);
    if point < -MAX_EXPONENT_EXPANSION || point.saturating_sub(len) > MAX_EXPONENT_EXPANSION {
        return Cow::Borrowed(lexeme);
    }
    let mut digits = int.bytes().chain(frac.bytes());
    let mut out = String::with_capacity(sign.len() + total + 4);
    out.push_str(sign);
    if point <= 0 {
        let zeros = usize::try_from(-point).unwrap_or(0);
        out.reserve(zeros + 2);
        out.push_str("0.");
        out.extend(core::iter::repeat_n('0', zeros));
        for b in digits {
            out.push(char::from(b));
        }
    } else if point >= len {
        let zeros = usize::try_from(point - len).unwrap_or(0);
        out.reserve(zeros);
        let mut wrote = false;
        for b in digits {
            if wrote || b != b'0' {
                out.push(char::from(b));
                wrote = true;
            }
        }
        out.extend(core::iter::repeat_n('0', zeros));
    } else {
        let split = usize::try_from(point).unwrap_or(0);
        let mut wrote = false;
        for b in digits.by_ref().take(split) {
            if wrote || b != b'0' {
                out.push(char::from(b));
                wrote = true;
            }
        }
        if !wrote {
            out.push('0');
        }
        out.push('.');
        for b in digits {
            out.push(char::from(b));
        }
    }
    Cow::Owned(out)
}
