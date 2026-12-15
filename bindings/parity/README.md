# Cross-binding parity cases

`cases.tsv` is one list of validation cases read by three test suites:

- `crates/mztab-m-api/tests/parity.rs` (the Rust facade);
- `bindings/python/tests/test_parity.py` (the Python package);
- `bindings/r/tests/testthat/test-parity.R` (the R package; skipped when
  the repository is not around it, as under `R CMD check`).

Every suite must report the same finding count, error count and set of
codes for each case. That keeps the bindings mirror images of the facade.

Columns (tab-separated, one header row):

| Column | Meaning |
|---|---|
| `name` | Case name, reported on failure |
| `input` | Path from the repository root, to a tracked file (the Bindings workflow checks out without submodules, so not under `third_party/`) |
| `format` | `tsv`, `json`, or empty to detect it |
| `layer` | `syntax`, `structure` or `semantic` |
| `severities` | Space-separated `CODE=LEVEL` overrides, or empty |
| `findings` | Expected number of findings |
| `errors` | Expected number of findings with severity `error` |
| `codes` | Expected distinct codes, sorted, space-separated |

To add a case, add a row and fill in the expected columns from the Rust
suite's failure message. Never copy them from a binding's output.
