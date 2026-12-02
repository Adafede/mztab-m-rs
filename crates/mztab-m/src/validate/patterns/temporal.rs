//! ISO 8601 date and time validation predicates.

fn two_digits(a: u8, b: u8) -> Option<u32> {
    (a.is_ascii_digit() && b.is_ascii_digit())
        .then(|| u32::from(a - b'0') * 10 + u32::from(b - b'0'))
}

/// Whether `text` is a valid ISO 8601 calendar date `YYYY-MM-DD`.
pub(in crate::validate) fn is_date(text: &str) -> bool {
    let [y1, y2, y3, y4, b'-', m1, m2, b'-', d1, d2] = *text.as_bytes() else {
        return false;
    };
    let (Some(yh), Some(yl), Some(m), Some(d)) = (
        two_digits(y1, y2),
        two_digits(y3, y4),
        two_digits(m1, m2),
        two_digits(d1, d2),
    ) else {
        return false;
    };
    let year = yh * 100 + yl;
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=max_day).contains(&d)
}

/// Whether `text` is `hh:mm:ss` (`00:00:00`-`23:59:59` or `24:00:00`),
/// optionally with fractional seconds and a timezone (`Z` or `±hh:mm` in
/// `±00:00`-`±14:00`).
pub(in crate::validate) fn is_time(text: &str) -> bool {
    let [h1, h2, b':', m1, m2, b':', s1, s2, rest @ ..] = text.as_bytes() else {
        return false;
    };
    let (Some(h), Some(m), Some(s)) = (
        two_digits(*h1, *h2),
        two_digits(*m1, *m2),
        two_digits(*s1, *s2),
    ) else {
        return false;
    };
    let (frac_nonzero, rest) = match rest.first() {
        Some(b'.') => {
            let frac = rest.get(1..).unwrap_or_default();
            let count = frac.iter().take_while(|c| c.is_ascii_digit()).count();
            if count == 0 {
                return false;
            }
            let nonzero = frac
                .get(..count)
                .is_some_and(|d| d.iter().any(|&c| c != b'0'));
            (nonzero, frac.get(count..).unwrap_or_default())
        }
        _ => (false, rest),
    };
    let clock = (h < 24 && m < 60 && s < 60) || (h == 24 && m == 0 && s == 0 && !frac_nonzero);
    let zone = match rest {
        [] | [b'Z'] => true,
        [b'+' | b'-', zh1, zh2, b':', zm1, zm2] => two_digits(*zh1, *zh2).is_some_and(|zh| {
            two_digits(*zm1, *zm2).is_some_and(|zm| (zh < 14 && zm < 60) || (zh == 14 && zm == 0))
        }),
        _ => false,
    };
    clock && zone
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::{is_date, is_time};

    #[test]
    fn dates_and_times() {
        assert!(
            is_date("2025-03-14")
                && is_date("2024-02-29")
                && is_date("1924-02-29")
                && is_date("0004-02-29")
                && is_date("2000-02-29")
                && is_date("2025-02-28")
                && is_date("2025-04-30")
                && is_date("2025-01-31")
                && !is_date("2025-02-29")
                && !is_date("1900-02-29")
                && !is_date("2025-00-10")
                && !is_date("2025-13-01")
                && !is_date("2025-01-00")
                && !is_date("2025-04-31")
                && !is_date("2025-01-32")
                && !is_date("2025-3-14")
                && !is_date("2025-0:-14")
                && !is_date("2025-ab-14")
                && !is_date("2025/03/14"),
            "dates"
        );
        for ok in [
            "09:45:30",
            "09:45:30.250Z",
            "09:45:30+02:00",
            "09:45:30-02:00",
            "23:59:59",
            "24:00:00",
            "24:00:00.0",
            "12:00:00+14:00",
            "12:00:00-14:00",
            "12:00:00+13:59",
        ] {
            assert!(is_time(ok), "{ok}");
        }
        for bad in [
            "09:45",
            "09:45:30.",
            "09:45:30+0200",
            "09-45-30",
            "09:ab:30",
            "09:45:30Y",
            "09:45:30*02:00",
            "24:00:00.1",
            "24:01:00",
            "24:00:01",
            "25:00:00",
            "23:60:00",
            "23:00:60",
            "12:00:00+14:01",
            "12:00:00+15:00",
            "12:00:00+13:60",
        ] {
            assert!(!is_time(bad), "{bad}");
        }
    }
}
