> Provenance: drafted by an AI coding agent from the 2026-11-21 audit, for
> the maintainer to review and file as issues. Delete this file once they
> are filed.

# Proposed issues

Each is a real gap found while checking the repository. The ones marked
**good first issue** need no knowledge of the codebase beyond the files
named.

## 1. Run jmzTab-m over the corpus and commit its outputs — DONE (2026-11-28)

`crates/mztab-m/tests/oracle/` now holds the 23 jmzTab-m CLI outputs (`21`
TSV spec examples and `2` reader fixtures), `tests/oracle.rs` runs un-ignored
in `cargo test`, and all disagreements are documented in
`expected-disagreements.tsv` and `DECISIONS.md`.

## 2. Pin and check remaining vocabularies (NCBITaxon, NCIT, PRIDE) the way PSI-MS, UO, BTO, CHMO, MSIO, OBI, and STATO are checked

UO (`v2026-10-12`), BTO (`v2022-10-26`), CHMO (`v2026-05-28`), MSIO (`v1.0.1`), OBI (`v2026-11-03`), and STATO (`v2026-04-20`) are now pinned with SHA-256 in `mk.local` and checked against the corpus (`crates/mztab-m-api/tests/golden/`). Very large ontologies (`NCBITaxon`, `NCIT`) and `PRIDE` (whose OBO lacks an `ontology:` header) remain unchecked against their real files.

## 3. Run `cargo deny` over the bindings' lockfiles — done

Done via `bindings/r/src/rust/deny.toml`, `./mk local:bindings-deny` (`mk.local`), and the `bindings-deny` job in `.github/workflows/bindings.yml`. `bindings/python` passes root `deny.toml` unchanged; `bindings/r/src/rust/deny.toml` documents the two transitive exceptions from `extendr-api 0.9.0` (`RUSTSEC-2024-0436` for `paste 1.0.15` and `syn@2.0.119`).

## 4. Build and test the Python wheel on macOS and Windows in CI — done

Done in `.github/workflows/bindings.yml` (`matrix.os: [ubuntu-latest, macos-latest, windows-latest]`) and `mk.local` (`task_bindings python`).

## 5. `R CMD check` the R package — done (CRAN vendoring remains per D-076)

POSIX `bindings/r/configure`, `bindings/r/cleanup`, and `bindings/r/src/Makevars.in` replace GNU-make extensions and report `rustc --version` before compilation. `./mk local:r-check` runs `R CMD check --no-manual --no-build-vignettes` (0 errors, 0 warnings, 0 notes) locally and in `.github/workflows/bindings.yml`; offline `crates.io` vendoring for CRAN (`D-076`) remains future release work.

## 6. Re-run the benchmarks with the current generator — done

Throughput stages were re-measured at `1f38d01` with the `SplitMix64` generator on `Apple M1 Pro` (`docs/BENCHMARKS.md`); the ~40-minute `dhat` heap benchmark stays dated `2026-11-18` with the `e9217d3` (`436,354 B`) streaming update noted.

## 7. Collect real-world mzTab-M files beyond the spec examples

All tests use the specification's 23 example files and hand-made fixtures.
Files exported by tools in current use (with licenses that allow
redistribution, or a script that downloads them by pinned URL and hash)
would show how this project behaves on what people actually produce.
