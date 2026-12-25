//! Mass spectrometry adduct and nativeID format predicates.

use super::{digits, is_positive_digits};

/// Whether `text` matches `^\[\d*M([+-][\w\d]+)*\]\d*[+-]$` (the SML and
/// SME pattern of the JSON Schema, used for SMF too; DECISIONS D-016),
/// rejecting explicit all-zero stoichiometry or charge (D-093).
pub(in crate::validate) fn is_adduct(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('[') else {
        return false;
    };
    let after_stoich = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    let stoich_len = rest.len() - after_stoich.len();
    if stoich_len > 0 && rest.bytes().take(stoich_len).all(|b| b == b'0') {
        return false;
    }
    let Some(mut rest) = after_stoich.strip_prefix('M') else {
        return false;
    };
    while let Some(after) = rest.strip_prefix(['+', '-']) {
        let next = after.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
        if next.len() == after.len() {
            return false;
        }
        rest = next;
    }
    let Some(tail) = rest.strip_prefix(']') else {
        return false;
    };
    let charge = tail.trim_start_matches(|c: char| c.is_ascii_digit());
    let charge_len = tail.len() - charge.len();
    if charge_len > 0 && tail.bytes().take(charge_len).all(|b| b == b'0') {
        return false;
    }
    charge == "+" || charge == "-"
}

#[derive(Clone, Copy)]
enum NativeValue {
    IdRef,
    Long,
    NonNegativeInt,
    PositiveInt,
}

/// The keys of the native spectrum id of each `id_format` term in spec
/// table 1 and PSI-MS 4.2.23, and their expected XML Schema value type.
const NATIVE_IDS: &[(&str, &[(&str, NativeValue)])] = &[
    (
        "MS:1000768",
        &[
            ("controllerType", NativeValue::NonNegativeInt),
            ("controllerNumber", NativeValue::PositiveInt),
            ("scan", NativeValue::PositiveInt),
        ],
    ),
    (
        "MS:1000769",
        &[
            ("function", NativeValue::PositiveInt),
            ("process", NativeValue::NonNegativeInt),
            ("scan", NativeValue::NonNegativeInt),
        ],
    ),
    (
        "MS:1000770",
        &[
            ("sample", NativeValue::NonNegativeInt),
            ("period", NativeValue::NonNegativeInt),
            ("cycle", NativeValue::NonNegativeInt),
            ("experiment", NativeValue::NonNegativeInt),
        ],
    ),
    ("MS:1000771", &[("scan", NativeValue::NonNegativeInt)]),
    ("MS:1000772", &[("scan", NativeValue::NonNegativeInt)]),
    ("MS:1000773", &[("file", NativeValue::IdRef)]),
    ("MS:1000774", &[("index", NativeValue::NonNegativeInt)]),
    ("MS:1000775", &[("file", NativeValue::IdRef)]),
    ("MS:1000776", &[("scan", NativeValue::NonNegativeInt)]),
    ("MS:1000777", &[("spectrum", NativeValue::NonNegativeInt)]),
    (
        "MS:1000823",
        &[
            ("declaration", NativeValue::NonNegativeInt),
            ("collection", NativeValue::NonNegativeInt),
            ("scan", NativeValue::NonNegativeInt),
        ],
    ),
    (
        "MS:1000929",
        &[
            ("source", NativeValue::IdRef),
            ("start", NativeValue::NonNegativeInt),
            ("end", NativeValue::NonNegativeInt),
        ],
    ),
    (
        "MS:1001186",
        &[
            ("frame", NativeValue::NonNegativeInt),
            ("scan", NativeValue::NonNegativeInt),
        ],
    ),
    (
        "MS:1001480",
        &[
            ("jobRun", NativeValue::NonNegativeInt),
            ("spotLabel", NativeValue::IdRef),
            ("spectrum", NativeValue::NonNegativeInt),
        ],
    ),
    ("MS:1001508", &[("scanId", NativeValue::NonNegativeInt)]),
    ("MS:1001526", &[("databasekey", NativeValue::Long)]),
    ("MS:1001528", &[("query", NativeValue::NonNegativeInt)]),
    ("MS:1001531", &[("databasekey", NativeValue::Long)]),
    ("MS:1001532", &[("databasekey", NativeValue::IdRef)]),
    ("MS:1001559", &[("file", NativeValue::IdRef)]),
    (
        "MS:1002532",
        &[
            ("frame", NativeValue::NonNegativeInt),
            ("scan", NativeValue::NonNegativeInt),
            ("frameType", NativeValue::NonNegativeInt),
        ],
    ),
    (
        "MS:1002818",
        &[
            ("frame", NativeValue::NonNegativeInt),
            ("scan", NativeValue::NonNegativeInt),
        ],
    ),
    ("MS:1002898", &[("scan", NativeValue::NonNegativeInt)]),
    ("MS:1003283", &[("frame", NativeValue::NonNegativeInt)]),
];

fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

const ANDI_MS_KEYS: &[(&str, NativeValue)] = &[("scan", NativeValue::PositiveInt)];

/// Whether `reference` has the form spec table 1 gives for the `id_format`
/// term `accession` (and `file_format`, when the ID format depends on it:
/// Andi-MS `MS:1002441` with `MS:1000776` requires `scan=xsd:positiveInteger`):
/// space-separated `key=value` pairs, in order, or UUID / forbidden-reference
/// rules for special formats. `None` for a term without a constrained syntax
/// (such as `MS:1001530` or `MS:1001562`).
pub(in crate::validate) fn native_id_ok(
    accession: &str,
    file_format: Option<&str>,
    reference: &str,
) -> Option<bool> {
    if accession == "MS:1000824" {
        return Some(false);
    }
    if accession == "MS:1002303" {
        return Some(is_uuid(reference));
    }
    let keys = if accession == "MS:1000776" && file_format == Some("MS:1002441") {
        ANDI_MS_KEYS
    } else {
        NATIVE_IDS.iter().find(|(a, _)| *a == accession)?.1
    };
    let mut parts = reference.split(' ');
    let matched = keys.iter().all(|(key, kind)| {
        parts.next().is_some_and(|part| {
            part.split_once('=').is_some_and(|(k, v)| {
                k == *key
                    && match kind {
                        NativeValue::IdRef => !v.is_empty(),
                        NativeValue::Long => v.parse::<i64>().is_ok(),
                        NativeValue::NonNegativeInt => digits(v),
                        NativeValue::PositiveInt => is_positive_digits(v),
                    }
            })
        })
    });
    Some(matched && parts.next().is_none())
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::{is_adduct, native_id_ok};

    #[test]
    fn adducts() {
        for ok in [
            "[M+H]1+",
            "[M]+",
            "[2M+Na]1+",
            "[M-H2O+H]1+",
            "[M+2H]2+",
            "[M-H]-",
            "[M+NH4]+",
            "[01M+H]+",
        ] {
            assert!(is_adduct(ok), "{ok}");
        }
        for bad in [
            "M+H", "[M+H]", "[M+]1+", "[X+H]1+", "[M+H]1", "[M+H]1+x", "[M*H]+", "[M+H", "[0M+H]+",
            "[00M]+", "[M+H]0+", "[M-H]0-", "[M+H]00+",
        ] {
            assert!(!is_adduct(bad), "{bad}");
        }
    }

    #[test]
    fn native_ids() {
        let ok = |acc, reference| native_id_ok(acc, None, reference);
        assert_eq!(ok("MS:1000776", "scan=0"), Some(true));
        assert_eq!(ok("MS:1000776", "scan=1"), Some(true));
        assert_eq!(ok("MS:1000776", "scan=1 extra=2"), Some(false));
        assert_eq!(
            native_id_ok("MS:1000776", Some("MS:1002441"), "scan=0"),
            Some(false)
        );
        assert_eq!(
            native_id_ok("MS:1000776", Some("MS:1002441"), "scan=1"),
            Some(true)
        );
        assert_eq!(
            native_id_ok("MS:1000776", Some("MS:1000566"), "scan=0"),
            Some(true)
        );
        assert_eq!(
            native_id_ok("MS:1000774", Some("MS:1002441"), "index=0"),
            Some(true)
        );
        assert_eq!(ok("MS:1001530", "anything"), None);
        assert_eq!(
            ok("MS:1000768", "controllerType=0 controllerNumber=1 scan=1"),
            Some(true)
        );
        assert_eq!(
            ok("MS:1000768", "controllerType=0 controllerNumber=0 scan=1"),
            Some(false)
        );
        assert_eq!(
            ok("MS:1000768", "controllerType=0 controllerNumber=1 scan=0"),
            Some(false)
        );
        assert_eq!(
            ok("MS:1000769", "function=1 process=0 scan=0"),
            Some(true)
        );
        assert_eq!(
            ok("MS:1000769", "function=0 process=0 scan=0"),
            Some(false)
        );
        assert_eq!(ok("MS:1000824", "scan=1"), Some(false));
        assert_eq!(
            ok("MS:1002303", "123e4567-e89b-12d3-a456-426614174000"),
            Some(true)
        );
        assert_eq!(ok("MS:1002303", "not-a-uuid"), Some(false));
        assert_eq!(
            ok("MS:1002303", "123e45670e89b12d3a456426614174000123"),
            Some(false)
        );
        assert_eq!(
            ok("MS:1002303", "123g4567-e89b-12d3-a456-426614174000"),
            Some(false)
        );
        assert_eq!(ok("MS:1001508", "scanId=42"), Some(true));
        assert_eq!(ok("MS:1002818", "frame=1 scan=2"), Some(true));
        assert_eq!(ok("MS:1003283", "frame=1"), Some(true));
        assert_eq!(
            ok("MS:1000823", "declaration=0 collection=0 scan=1"),
            Some(true)
        );
        assert_eq!(
            ok("MS:1000929", "source=run1 start=1 end=10"),
            Some(true)
        );
        assert_eq!(
            ok("MS:1001480", "jobRun=1 spotLabel=A1 spectrum=2"),
            Some(true)
        );
        assert_eq!(
            ok("MS:1002532", "frame=1 scan=2 frameType=0"),
            Some(true)
        );
        assert_eq!(ok("MS:1001526", "databasekey=-42"), Some(true));
        assert_eq!(
            ok("MS:1001526", "databasekey=9223372036854775807"),
            Some(true)
        );
        assert_eq!(
            ok("MS:1001526", "databasekey=-9223372036854775808"),
            Some(true)
        );
        assert_eq!(
            ok("MS:1001526", "databasekey=9223372036854775808"),
            Some(false)
        );
        assert_eq!(ok("MS:1001526", "databasekey=abc"), Some(false));
        assert_eq!(ok("MS:1001532", "databasekey=k1"), Some(true));
        assert_eq!(ok("MS:1001528", "query=5"), Some(true));
        assert_eq!(ok("MS:1002898", "scan=7"), Some(true));
    }
}
