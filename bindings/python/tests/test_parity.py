"""The cross-binding parity cases (bindings/parity/cases.tsv).

The Rust facade and the R package read the same file and must report the
same results.
"""

import csv
import pathlib
import unittest

import mztab_m

ROOT = pathlib.Path(__file__).resolve().parents[3]
CASES = ROOT / "bindings/parity/cases.tsv"


class Parity(unittest.TestCase):
    def test_cases(self):
        with CASES.open(encoding="utf-8", newline="") as f:
            cases = list(csv.DictReader(f, delimiter="\t"))
        self.assertGreaterEqual(len(cases), 8)
        for case in cases:
            with self.subTest(case["name"]):
                severities = dict(s.split("=", 1) for s in case["severities"].split())
                findings = mztab_m.validate(
                    (ROOT / case["input"]).read_bytes(),
                    layer=case["layer"],
                    severities=severities,
                    format=case["format"] or None,
                )
                errors = sum(f["severity"] == "error" for f in findings)
                codes = " ".join(sorted({f["code"] for f in findings}))
                self.assertEqual(
                    (str(len(findings)), str(errors), codes),
                    (case["findings"], case["errors"], case["codes"]),
                )


if __name__ == "__main__":
    unittest.main()
