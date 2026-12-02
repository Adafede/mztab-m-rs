//! Mass spectrometry adduct and nativeID format predicates.

use super::{digits, is_positive_digits};

/// Whether `text` matches `^\[\d*M([+-][\w\d]+)*\]\d*[+-]$` (the SML and
/// SME pattern of the JSON Schema, used for SMF too; DECISIONS D-016).
pub(in crate::validate) fn is_adduct(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('[') else {
        return false;
    };
    let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    let Some(mut rest) = rest.strip_prefix('M') else {
        return false;
    };
    loop {
        match rest.as_bytes().first() {
            Some(b'+' | b'-') => {
                let after = rest.get(1..).unwrap_or_default();
                let word = after.len()
                    - after
                        .trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_')
                        .len();
                if word == 0 {
                    return false;
                }
                rest = after.get(word..).unwrap_or_default();
            }
            Some(b']') => break,
            _ => return false,
        }
    }
    let charge = rest
        .get(1..)
        .unwrap_or_default()
        .trim_start_matches(|c: char| c.is_ascii_digit());
    charge == "+" || charge == "-"
}

#[derive(Clone, Copy)]
enum NativeValue {
    IdRef,
    NonNegativeInt,
    PositiveInt,
}

/// The keys of the native spectrum id of each `id_format` term in spec
/// table 1, and their expected XML Schema value type.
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
];

/// Whether `reference` has the form spec table 1 gives for the `id_format`
/// term `accession`: space-separated `key=value` pairs, in order. `None`
/// for a term the table does not constrain (such as `MS:1001530`, any
/// string).
pub(in crate::validate) fn native_id_ok(accession: &str, reference: &str) -> Option<bool> {
    let (_, keys) = NATIVE_IDS.iter().find(|(a, _)| *a == accession)?;
    let mut parts = reference.split(' ');
    let matched = keys.iter().all(|(key, kind)| {
        parts.next().is_some_and(|part| {
            part.split_once('=').is_some_and(|(k, v)| {
                k == *key
                    && match kind {
                        NativeValue::IdRef => !v.is_empty(),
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
        ] {
            assert!(is_adduct(ok), "{ok}");
        }
        for bad in [
            "M+H", "[M+H]", "[M+]1+", "[X+H]1+", "[M+H]1", "[M+H]1+x", "[M*H]+", "[M+H",
        ] {
            assert!(!is_adduct(bad), "{bad}");
        }
    }

    #[test]
    fn native_ids() {
        assert_eq!(native_id_ok("MS:1000776", "scan=1"), Some(true));
        assert_eq!(native_id_ok("MS:1000776", "scan=1 extra=2"), Some(false));
        assert_eq!(native_id_ok("MS:1001530", "anything"), None);
        assert_eq!(
            native_id_ok("MS:1000768", "controllerType=0 controllerNumber=1 scan=1"),
            Some(true)
        );
        assert_eq!(
            native_id_ok("MS:1000768", "controllerType=0 controllerNumber=0 scan=1"),
            Some(false)
        );
        assert_eq!(
            native_id_ok("MS:1000768", "controllerType=0 controllerNumber=1 scan=0"),
            Some(false)
        );
        assert_eq!(
            native_id_ok("MS:1000769", "function=1 process=0 scan=0"),
            Some(true)
        );
        assert_eq!(
            native_id_ok("MS:1000769", "function=0 process=0 scan=0"),
            Some(false)
        );
    }
}
