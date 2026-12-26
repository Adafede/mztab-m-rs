"""Tests for structured parse/write, Vocabulary, and param helpers."""

from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

import mztab_m

MINI_OBO = """format-version: 1.2
data-version: 4.1.195
ontology: ms

[Term]
id: MS:1000133
name: collision-induced dissociation
synonym: "CID" EXACT []

[Term]
id: MS:1000584
name: mzML format

[Term]
id: MS:1000776
name: scan number only nativeID format
"""


class StructuredApiTests(unittest.TestCase):
    def test_param_roundtrip(self) -> None:
        formatted = mztab_m.format_param(
            "SpectraST", cv_label="MS", accession="MS:1001477", value="1.0"
        )
        self.assertEqual(formatted, "[MS, MS:1001477, SpectraST, 1.0]")
        parsed = mztab_m.parse_param(formatted)
        self.assertEqual(
            parsed,
            {
                "cv_label": "MS",
                "accession": "MS:1001477",
                "name": "SpectraST",
                "value": "1.0",
            },
        )
        user = mztab_m.format_param("a, b", value="x")
        self.assertEqual(user, '[, , "a, b", x]')
        with self.assertRaises(ValueError):
            mztab_m.format_param("bad", cv_label="MS")
        with self.assertRaises(ValueError):
            mztab_m.parse_param("not-a-param")

    def test_vocabulary_reuse(self) -> None:
        vocab = mztab_m.Vocabularies([MINI_OBO])
        self.assertEqual(vocab.term_count, 3)
        self.assertEqual(len(vocab), 1)
        doc = (
            "MTD\tmzTab-version\t2.1.0-M\n"
            "MTD\tmzTab-profile\tM+S\n"
            "MTD\tmzTab-ID\tV1\n"
            "MTD\tcv[1]-label\tMS\n"
            "MTD\tcv[1]-full_name\tPSI-MS\n"
            "MTD\tcv[1]-version\t4.1.195\n"
            "MTD\tcv[1]-uri\thttps://purl.obolibrary.org/obo/ms.obo\n"
            "MTD\tms_run[1]-location\tfile:///a.mzML\n"
            "MTD\tms_run[1]-format\t[MS, MS:1000584, mzML format, ]\n"
            "MTD\tms_run[1]-id_format\t[MS, MS:1000776, scan number only nativeID format, ]\n"
            "MTD\tms_run[1]-fragmentation_method[1]\t[MS, MS:1000133, CID, ]\n"
        )
        findings = vocab.validate(doc)
        self.assertFalse(any(f["code"] == "MZT-X005" for f in findings))

    def test_write_parse_read_write_file_and_base_merge(self) -> None:
        meta = [
            ("mzTab-version", "2.1.0-M"),
            ("mzTab-profile", "M+S+F"),
            ("mzTab-ID", "PY-1"),
        ]
        sml = {
            "SML_ID": ["1", "2"],
            "chemical_name": ["Glucose", None],
            "theoretical_neutral_mass": ["180.0634", "200.5"],
        }
        tsv = mztab_m.write(
            meta,
            sml=sml,
            comments=["header note"],
            trailing_comments=["trailer note"],
        )
        self.assertIn("COM\theader note\n", tsv)
        self.assertIn("COM\ttrailer note\n", tsv)
        parsed = mztab_m.parse(tsv)
        self.assertEqual(parsed["comments"], ["header note", "trailer note"])
        self.assertEqual(parsed["sml"]["chemical_name"], ["Glucose", None])
        self.assertEqual(parsed["sml"]["SML_ID"], ["1", "2"])

        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "out.mztab"
            mztab_m.write_file(str(p), meta, sml=sml, comments=["c1"])
            roundtrip = mztab_m.read_file(str(p))
            self.assertEqual(roundtrip["comments"], ["c1"])
            self.assertEqual(roundtrip["sml"]["chemical_name"], ["Glucose", None])

        merged = mztab_m.write([("title", "New")], base=tsv)
        self.assertIn("MTD\ttitle\tNew\n", merged)
        self.assertIn("SML\t1\tGlucose\t180.0634\n", merged)

        with self.assertRaises(ValueError):
            mztab_m.write(meta, sml={"SML_ID": ["1"], "chemical_name": ["a", "b"]})

    def test_parse_orient_rows_and_typed_columns(self) -> None:
        import array

        meta = [
            ("mzTab-version", "2.1.0-M"),
            ("mzTab-profile", "M+S"),
            ("mzTab-ID", "FAST-1"),
        ]
        sml = {
            "SML_ID": [1, 2, 3],
            "exp_mass_to_charge": array.array("d", [100.5, float("nan"), 0.0]),
            "best_id_confidence_value": [0.95, None, -0.0],
            "chemical_name": ["A", None, "C"],
        }
        tsv = mztab_m.write(meta, sml=sml, comments=["fast"])
        self.assertIn("SML\t1\t100.5\t0.95\tA\n", tsv)
        self.assertIn("SML\t2\tNaN\tnull\tnull\n", tsv)
        self.assertIn("SML\t3\t0\t0\tC\n", tsv)

        fast = mztab_m.parse(tsv, validate=False, orient="columns")
        self.assertEqual(fast["findings"], [])
        self.assertEqual(fast["comments"], ["fast"])
        self.assertEqual(fast["sml"]["SML_ID"], ["1", "2", "3"])
        self.assertEqual(fast["sml"]["chemical_name"], ["A", None, "C"])

        rows = mztab_m.parse(tsv, validate=False, orient="rows")
        self.assertEqual(rows["sml"][0]["SML_ID"], "1")
        self.assertEqual(rows["sml"][1]["chemical_name"], None)
        self.assertEqual(rows["sml"][2]["exp_mass_to_charge"], "0")

        with self.assertRaises(ValueError):
            mztab_m.parse(tsv, orient="invalid")


    def test_nan_is_written_and_infinity_is_rejected(self) -> None:
        import array

        meta = [("mzTab-version", "2.1.0-M")]
        nan = float("nan")
        for column in ([nan, None], [nan, "x"], array.array("d", [nan, 1.5])):
            smf = {"SMF_ID": [1, 2], "exp_mass_to_charge": column}
            self.assertIn("SMF\t1\tNaN\n", mztab_m.write(meta, smf=smf))
            parsed = mztab_m.parse(mztab_m.write(meta, smf=smf, format="json"))
            self.assertEqual(parsed["smf"]["exp_mass_to_charge"][0], "NaN")
        for inf in (float("inf"), float("-inf")):
            for column in ([inf], [inf, "x"], array.array("d", [inf])):
                smf = {"SMF_ID": list(range(len(column))), "exp_mass_to_charge": column}
                for fmt in ("tsv", "json"):
                    with self.assertRaises(ValueError):
                        mztab_m.write(meta, smf=smf, format=fmt)

    def test_unvalidated_parse_returns_the_same_data(self) -> None:
        tsv = (
            "MTD\tmzTab-version\t2.1.0-M\n"
            "SMH\tSML_ID\tchemical_name\tbest_id_confidence_value\n"
            "SML\t1\t\t 0.5 \n"
        )
        checked = mztab_m.parse(tsv)
        unchecked = mztab_m.parse(tsv, validate=False)
        self.assertTrue(checked["findings"])
        self.assertEqual(unchecked["findings"], [])
        self.assertEqual(unchecked["sml"], checked["sml"])
        self.assertEqual(unchecked["metadata"], checked["metadata"])

    def test_exported_typed_dicts_and_empty_string_cells(self) -> None:
        for name in ("Finding", "CodeInfo", "InspectResult", "ParamParts", "ParsedDocument"):
            self.assertIn(name, mztab_m.__all__)
            self.assertTrue(hasattr(mztab_m, name), name)

        meta = [("mzTab-version", "2.1.0-M"), ("mzTab-ID", "EMPTY-PY")]
        sml = {"SML_ID": ["1"], "chemical_name": [""], "reliability": [""]}
        tsv = mztab_m.write(meta, sml=sml, format="tsv")
        self.assertIn("SML\t1\tnull\tnull\n", tsv)
        js = mztab_m.write(meta, sml=sml, format="json")
        parsed = mztab_m.parse(js, format="json")
        self.assertEqual(parsed["sml"]["chemical_name"], [None])
        self.assertEqual(parsed["sml"]["reliability"], [None])

    def test_write_file_surfaces_mid_stream_io_error(self) -> None:
        dev_full = Path("/dev/full")
        if not dev_full.exists():
            self.skipTest("/dev/full not available")
        meta = [("mzTab-version", "2.1.0-M"), ("mzTab-ID", "IO-ERR")]
        # Exceed the 256 KiB BufWriter threshold so flush fails mid-stream.
        sml = {"SML_ID": list(range(1, 50_000))}
        with self.assertRaises(OSError):
            mztab_m.write_file(str(dev_full), meta, sml=sml, format="tsv")

    def test_mixed_large_ints_and_decimal_and_real_scalars(self) -> None:
        from decimal import Decimal
        import numbers

        meta = [("mzTab-version", "2.1.0-M"), ("mzTab-ID", "NUM")]
        big = 2**53 + 1
        huge = 10**40
        sml = {
            "SML_ID": [1, 2, 3, 4],
            "opt_global_mix": [1.5, big, -big, huge],
        }
        tsv = mztab_m.write(meta, sml=sml, format="tsv")
        self.assertIn(f"SML\t2\t{big}\n", tsv)
        self.assertIn(f"SML\t3\t-{big}\n", tsv)
        self.assertIn(f"SML\t4\t{huge}\n", tsv)

        dec_sml = {
            "SML_ID": [1, 2, 3, 4, 5],
            "abundance_assay[1]": [
                Decimal("1e-7"),
                Decimal("1E+20"),
                Decimal("-1.25E-4"),
                Decimal("NaN"),
                Decimal("sNaN"),
            ],
        }
        dec_tsv = mztab_m.write(meta, sml=dec_sml, format="tsv")
        self.assertIn("SML\t1\t0.0000001\n", dec_tsv)
        self.assertIn("SML\t2\t100000000000000000000\n", dec_tsv)
        self.assertIn("SML\t3\t-0.000125\n", dec_tsv)
        self.assertIn("SML\t4\tNaN\n", dec_tsv)
        self.assertIn("SML\t5\tNaN\n", dec_tsv)
        self.assertEqual(mztab_m.validate(dec_tsv, layer="syntax"), [])

        for inf in (Decimal("Infinity"), Decimal("-Infinity")):
            for fmt in ("tsv", "json"):
                with self.assertRaises(ValueError):
                    mztab_m.write(
                        meta,
                        sml={"SML_ID": [1], "abundance_assay[1]": [inf]},
                        format=fmt,
                    )

        class FloatLike(numbers.Real):
            def __init__(self, v: float) -> None:
                self._v = v

            def __float__(self) -> float:
                return self._v

            def __str__(self) -> str:
                return repr(self._v)

            __abs__ = __add__ = __ceil__ = __eq__ = __floor__ = __floordiv__ = (
                __le__
            ) = __lt__ = __mod__ = __mul__ = __neg__ = __pos__ = __pow__ = (
                __radd__
            ) = __rfloordiv__ = __rmod__ = __rmul__ = __round__ = __rpow__ = (
                __rtruediv__
            ) = __truediv__ = __trunc__ = lambda self, *a: NotImplemented

        real_tsv = mztab_m.write(
            meta,
            sml={
                "SML_ID": [1, 2],
                "abundance_assay[1]": [FloatLike(1e-7), FloatLike(float("nan"))],
            },
            format="tsv",
        )
        self.assertIn("SML\t1\t0.0000001\n", real_tsv)
        self.assertIn("SML\t2\tNaN\n", real_tsv)
        self.assertEqual(mztab_m.validate(real_tsv, layer="syntax"), [])
        with self.assertRaises(ValueError):
            mztab_m.write(
                meta,
                sml={"SML_ID": [1], "abundance_assay[1]": [FloatLike(float("inf"))]},
                format="tsv",
            )

    def test_write_and_write_file_accept_non_dict_mappings(self) -> None:
        from collections import UserDict
        from types import MappingProxyType

        meta = [("mzTab-version", "2.1.0-M"), ("mzTab-ID", "MAP")]
        proxy = MappingProxyType({"SML_ID": [1], "chemical_name": ["Glucose"]})
        udict = UserDict({"SML_ID": [2], "chemical_name": ["Caffeine"]})
        self.assertIn("SML\t1\tGlucose\n", mztab_m.write(meta, sml=proxy, format="tsv"))
        js = mztab_m.write(meta, sml=udict, format="json")
        self.assertEqual(mztab_m.parse(js, format="json")["sml"]["chemical_name"], ["Caffeine"])
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "out.mztab"
            mztab_m.write_file(str(path), meta, sml=proxy, format="tsv")
            self.assertIn("SML\t1\tGlucose\n", path.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
