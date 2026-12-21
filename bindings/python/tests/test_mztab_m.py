"""Tests of the Python package (run with pytest, or `python -m unittest`)."""

import pathlib
import types
import unittest

import mztab_m

ROOT = pathlib.Path(__file__).resolve().parents[3]
BASE = (ROOT / "crates/mztab-m/tests/golden/full.canonical.mztab").read_text(encoding="utf-8")
BASE_JSON = (ROOT / "crates/mztab-m/tests/golden/full.json").read_text(encoding="utf-8")


class Validate(unittest.TestCase):
    def test_the_base_document_is_valid(self):
        self.assertEqual(mztab_m.validate(BASE), [])
        self.assertEqual(mztab_m.validate(BASE.encode()), [], "bytes")
        self.assertEqual(mztab_m.validate(bytearray(BASE.encode())), [], "bytearray")
        self.assertEqual(mztab_m.validate(BASE_JSON), [], "JSON")

    def test_findings_are_dicts(self):
        bad = BASE.replace("\t2.1.0-M\n", "\t2.1\n", 1)
        (finding,) = mztab_m.validate(bad)
        self.assertEqual(finding["code"], "MZT-S006")
        self.assertEqual(finding["severity"], "error")
        self.assertEqual(finding["layer"], "syntax")
        self.assertEqual((finding["line"], finding["column"], finding["cell"]), (1, 22, 3))
        self.assertTrue(finding["spec"].startswith("https://github.com/HUPO-PSI/mzTab-M/blob/"))
        self.assertIsNotNone(finding["detail"])

    def test_options(self):
        missing = "MTD\tmzTab-version\t2.1.0-M\n"
        structure = mztab_m.validate(missing, layer="structure")
        self.assertTrue(any(f["code"] == "MZT-T009" for f in structure))
        self.assertEqual(mztab_m.validate(missing, layer="syntax"), [])
        quiet = mztab_m.validate(missing, severities={"MZT-T009": "off", "MZT-T011": "off"})
        self.assertFalse(any(f["code"] == "MZT-T009" for f in quiet))
        proxy_quiet = mztab_m.validate(
            missing,
            severities=types.MappingProxyType({"MZT-T009": "off", "MZT-T011": "off"}),
        )
        self.assertFalse(any(f["code"] == "MZT-T009" for f in proxy_quiet))
        obo = "[Term]\nid: MS:1\nname: x\n"
        terms = mztab_m.validate(BASE, vocabularies=[obo])
        self.assertTrue(any(f["code"] == "MZT-X004" for f in terms))
        for bad in [
            dict(layer="all"),
            dict(severities={"MZT-T009": "loud"}),
            dict(severities={"MZT-T009=off": "off"}),
            dict(format="xml"),
        ]:
            with self.assertRaises(ValueError):
                mztab_m.validate(BASE, **bad)
        with self.assertRaises(TypeError):
            mztab_m.validate(BASE, vocabularies=obo)
        with self.assertRaises(TypeError):
            mztab_m.validate(BASE, vocabularies=b"[Term]\n")
        with self.assertRaises(TypeError):
            mztab_m.validate([77, 84, 68])
        with self.assertRaises(UnicodeEncodeError):
            mztab_m.validate("\ud800")
        with self.assertRaises(TypeError):
            mztab_m.validate(3)

    def test_charge_and_bare_spectra_ref(self):
        zero_charge = BASE.replace(
            "SMF\t1\t1|2\t1\t[M+H]1+\t[, , monoisotopic, ]\t181.0709\t1\t",
            "SMF\t1\t1|2\t1\t[M+H]1+\t[, , monoisotopic, ]\t181.0709\t0\t",
        )
        self.assertEqual(
            [f["code"] for f in mztab_m.validate(zero_charge)],
            ["MZT-T040"],
        )
        signed_and_bare = BASE.replace(
            "SMF\t1\t1|2\t1\t[M+H]1+\t[, , monoisotopic, ]\t181.0709\t1\t",
            "SMF\t1\t1|2\t1\t[M+H]1+\t[, , monoisotopic, ]\t181.0709\t-1\t",
        ).replace(
            "ms_run[1]:controllerType=0 controllerNumber=1 scan=200",
            "ms_run[1]",
        )
        self.assertEqual(mztab_m.validate(signed_and_bare), [])
        roundtrip = mztab_m.convert(mztab_m.convert(signed_and_bare, "json"), "tsv")
        self.assertEqual(roundtrip, signed_and_bare)


class Convert(unittest.TestCase):
    def test_both_ways(self):
        self.assertEqual(mztab_m.convert(BASE, "json"), BASE_JSON.rstrip("\n"))
        self.assertEqual(mztab_m.convert(BASE_JSON, "tsv"), BASE)
        self.assertEqual(mztab_m.canonical(BASE), BASE)
        self.assertEqual(mztab_m.canonical(BASE_JSON, format="json"), BASE_JSON.rstrip("\n"))
        with self.assertRaises(ValueError):
            mztab_m.convert(BASE, "xml")
        with self.assertRaises(ValueError):
            mztab_m.convert(BASE, "json", format="xml")
        ragged = (
            '{"metadata":{"assay":[{"id":1,"name":"a"}]},'
            '"smallMoleculeFeature":[{"smf_id":1,"abundance_assay":[1,2]}]}'
        )
        with self.assertRaises(ValueError):
            mztab_m.canonical(ragged, format="json")

    def test_lossy(self):
        unknown = BASE.replace("MTD\ttitle\t", "MTD\tnot-a-key\tx\nMTD\ttitle\t", 1)
        with self.assertRaises(ValueError):
            mztab_m.convert(unknown, "json")
        self.assertEqual(mztab_m.convert(unknown, "json", lossy=True), BASE_JSON.rstrip("\n"))


class Inspect(unittest.TestCase):
    def test_facts_and_invalid_utf8(self):
        facts = mztab_m.inspect(BASE)
        expected_keys = {
            "version",
            "id",
            "title",
            "profile",
            "tables_profile",
            "ms_runs",
            "assays",
            "study_variables",
            "samples",
            "cvs",
            "sml_rows",
            "smf_rows",
            "sme_rows",
            "reader_findings",
            "reader_errors",
        }
        self.assertEqual(set(facts.keys()), expected_keys)
        self.assertEqual(facts["version"], "2.1.0-M")
        self.assertEqual(facts["tables_profile"], "M+S+F+E")
        self.assertEqual(facts["sml_rows"], 2)
        self.assertIsNone(mztab_m.inspect("MTD\ttitle\tx\n")["sml_rows"])

        # Prohibited profile M+S+E is reported explicitly instead of None.
        mse = "MTD\tmzTab-version\t2.1.0-M\nSMH\tSML_ID\nSML\t1\nSEH\tSME_ID\nSME\t1\n"
        self.assertEqual(mztab_m.inspect(mse)["tables_profile"], "M+S+E")

        # Raw invalid UTF-8 bytes report MZT-S008 cleanly.
        utf8_findings = mztab_m.validate(b"MTD\ttitle\t\xff\n", layer="syntax")
        self.assertEqual([f["code"] for f in utf8_findings], ["MZT-S008"])
        expected_finding_keys = {
            "code",
            "severity",
            "layer",
            "line",
            "column",
            "cell",
            "location",
            "summary",
            "detail",
            "spec",
        }
        self.assertEqual(set(utf8_findings[0].keys()), expected_finding_keys)

    def test_codes_exports_and_vocabulary(self):
        codes = mztab_m.codes()
        expected_code_keys = {"code", "layer", "requirement", "summary", "spec"}
        self.assertEqual(set(codes[0].keys()), expected_code_keys)
        self.assertTrue(any(c["code"] == "MZT-T009" and c["requirement"] == "MUST" for c in codes))
        self.assertEqual(len(mztab_m.SPEC_COMMIT), 40)
        self.assertEqual(mztab_m.SPEC_VERSION, "2.1.0-M")
        self.assertTrue(mztab_m.__version__)
        self.assertEqual(mztab_m.vocabulary_size("[Term]\nid: MS:1\n"), 1)
        with self.assertRaises(TypeError):
            mztab_m.vocabulary_size(b"[Term]\n")

        # Every symbol named in __all__ is importable at runtime (including TypedDicts).
        ns: dict[str, object] = {}
        exec("from mztab_m import *", ns)
        for name in mztab_m.__all__:
            self.assertIn(name, ns, f"missing runtime export {name}")

    def test_reusable_vocabularies(self):
        obo = 'ontology: ms\n\n[Term]\nid: MS:1\nname: x\nsynonym: "alt" EXACT []\n'
        vocab = mztab_m.Vocabularies([obo])
        self.assertEqual(len(vocab), 1)
        self.assertEqual(vocab.term_count, 1)
        ok_doc = "MTD\tmzTab-version\t2.1.0-M\nMTD\tcustom[1]\t[MS, MS:1, alt, ]\n"
        bad_doc = "MTD\tmzTab-version\t2.1.0-M\nMTD\tcustom[1]\t[MS, MS:999, nope, ]\n"
        self.assertFalse(any(f["code"] == "MZT-X005" for f in vocab.validate(ok_doc)))
        self.assertEqual(
            vocab.validate(bad_doc),
            mztab_m.validate(bad_doc, vocabularies=vocab),
        )
        self.assertTrue(any(f["code"] == "MZT-X004" for f in vocab.validate(bad_doc)))


if __name__ == "__main__":
    unittest.main()
