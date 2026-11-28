# Status

Last checked on 2026-11-24. `./mk ci`, `./mk site`, `./mk bindings`, and
`./mk coverage` pass locally on 2026-11-24; `./mk ci-nightly-checks`
(`powerset`, `miri`, `outdated`, `local:vocab`) and full-workspace mutation
testing passed locally on 2026-11-22, and GitHub Actions (`CI Quality Gate`,
`Bindings`, and `Docs and Demo Site`) pass on `ubuntu-latest`. Everything
described as verified was run on 2026-11-24 unless noted otherwise; the
commands are in [Verified how](#verified-how).

**In one line:** the Rust library and the `mztab-m` command work on every
example file of the specification, with a large test suite and passing CI on
Linux, but nothing is published, the specification itself is an unreleased
draft, and most of the choices about how to read that draft have not been
reviewed by anyone outside the project.

## Components

Labels: **Stable** (rely on it) · **Working** (works in verified scenarios,
tests exist, API and output may change) · **Working, needs rework** ·
**Prototype** · **Experimental** · **Broken / Known issues** · **Planned**.
Nothing here is Stable yet.

| Component | Status | Verified, and how | Known limitations | Next level needs |
|---|---|---|---|---|
| Core TSV reader (`mztab_m::parse`, `parse_bytes`) | Working | Workspace tests, including findings for all 21 spec example files pinned in `corpus.txt`; property tests; wasm32 tests | Rules follow a draft spec; 12 interpretation questions are OPEN in [DECISIONS.md](DECISIONS.md) (9 D-entries, 3 J-rows) | Outside review of the decisions; a released 2.1 spec; real-world files beyond the spec examples |
| Streaming reader (`StreamReader`) | Working | Tests and a property test that it equals a whole read; a 1 GB synthetic file was streamed on 2026-11-18 ([BENCHMARKS.md](docs/BENCHMARKS.md)) | Not re-run since | Same as above |
| Writer (canonical form, byte-exact round trip) | Working | Round-trip tests and properties; `mztab-m fmt --check` run on a spec example | Non-string cells with spaces around them are not written back byte-exact (D-056) | Same as above |
| Structure validator | Working | Tests per rule and per finding code; each code links an anchor that exists in the pinned spec (tested) | 50 decisions behind the rules are PROPOSED (37 D-entries, 13 J-rows), 12 OPEN | Review of DECISIONS.md; comparison with jmzTab-m (see below) |
| Semantic validator with PSI-MS and UO | Working | CV-mapping rules regenerated from the spec's mapping file in a test; all spec examples checked against PSI-MS 4.2.17 and UO 2026-10-12 (`./mk local:vocab`, goldens `psi-ms.txt` and `uo.txt`) | Vocabulary tests are marked `#[ignore]` and run only via `./mk local:vocab` (nightly gate) | — |
| Semantic validator with other vocabularies (OBI, NCBITaxon, …) | Prototype | Terms are checked for form and declaration only | Never run against the real files | Download and pin them like PSI-MS and UO |
| JSON reading and writing (feature `json`) | Working, needs rework | Tests, golden `full.json`, outcome for every spec example | Goes through TSV text (D-071), so it is 3–8× slower than TSV and cannot keep what TSV cannot hold (e.g. where JSON comments were); follows a draft JSON schema | A direct JSON ↔ model path |
| `mztab-m-obo` (OBO term lookup) | Working | Own tests; used for the PSI-MS run | Reads what lookups need, not the whole OBO 1.4 format | — |
| `mztab-m-api` | Working (internal) | Tests; used by the command and both bindings | An internal layer, not a public API | — |
| `mztab-m` command | Working | Binary tests; installed with `cargo install --path` from a fresh clone; `validate`, `validate --cv`, `convert --to json`, `inspect`, `fmt --check` run by hand on a spec example | Only installable from source | Publish |
| Python package (`mztab_m`) | Prototype | Wheel built with maturin 1.16.0 on macOS arm64 (Python 3.15, `abi3-py3.9`) via root `pyproject.toml` + `uv.lock` (`uv pip install .`, `uv sync --frozen`, `./mk bindings python`); `cargo deny` passes via `./mk local:bindings-deny`, `Bindings` workflow targets Linux, macOS, and Windows, and 7 unittest tests + doctests pass | Not on PyPI | Publish |
| R package (`mztabm`) | Prototype | Installed and tested on R 4.6.2 (macOS arm64) via both self-contained source tarballs (`devtools::install()`, `./mk bindings r` with `bootstrap.R`) and direct checkout `R CMD INSTALL`, with 38 testthat checks passing, `cargo deny` passing (`bindings/r/src/rust/deny.toml`), zero Cargo warnings, and `R CMD check --no-manual --no-build-vignettes` (`./mk local:r-check`) returning `Status: OK`; Linux `x86_64` in GitHub Actions (`Bindings`) | Not on CRAN; external `crates.io` dependencies still need offline vendoring for CRAN (D-076); `--as-cran` warns locally on host `CFLAGS` (`-mcpu=native`/`-Wno-c23-extensions`) and missing `checkbashisms`; Windows untested | Vendor `crates.io` dependencies; `--as-cran` clean check on CI |
| Browser demo (`crates/mztab-m-wasm`) | Prototype | The wasm module builds (`./mk local:demo`), its 3 tests pass natively and on wasm32, and the accessible page includes a bundled example, multi-OBO support, and a client-side privacy note; live at [adafede.github.io/mztab-m-rs/demo/](https://adafede.github.io/mztab-m-rs/demo/) | Not yet tested across multiple browsers on the live URL | Cross-browser testing on the live URL |
| Docs site & findings reference (`docs/site/`, `docs/findings.md`) | Working | `./mk site` builds mdBook + WASM demo + rustdoc with `-D warnings`, verifies `docs/findings.md` matches `Code::ALL`, and passes `lychee --offline` with 0 errors; deployed via GitHub Pages at [adafede.github.io/mztab-m-rs/](https://adafede.github.io/mztab-m-rs/) | — | — |
| Benchmarks (`benches/`) | Working | Throughput benchmarks refreshed on Apple M1 Pro at `1f38d01` (`2026-11-28`) with current `SplitMix64` generator; builds (`cargo bench --no-run`) and checks in `./mk ci`; `dhat` heap table remains from `2026-11-18` with `F-010` streaming update (`e9217d3`) | One laptop (`Apple M1 Pro`); `dhat` suite (~40 min) not re-run at `1f38d01` | Re-run `heap` and test more machines |
| Fuzz targets (`fuzz/`) | Experimental | `cargo check --manifest-path fuzz/Cargo.toml` passes in `./mk ci`; the JSON target found three bugs during development (D-071) | Fuzzing itself needs nightly Rust | Run in CI nightly |
| Comparison with jmzTab-m (`tests/oracle.rs`) | Working | Committed jmzTab-m outputs for all 21 TSV spec examples and both fixtures in `crates/mztab-m/tests/oracle/`; `tests/oracle.rs` runs un-ignored and every disagreement is documented in `expected-disagreements.tsv` and `DECISIONS.md` (`J-01`–`J-20`, `D-013`, `D-014`, `D-066`) | `oracle.yml` invokes `jmztabm-cli` without `-s` (no semantic validation) | Re-run `.github/workflows/oracle.yml` on GitHub when submodules bump |
| GitHub Actions workflows | Working | Pinned by SHA; the `actions` gate (`zizmor`) passes; `ci.yml`, `bindings.yml`, and `pages.yml` pass on `ubuntu-latest` | `nightly.yml` failed on 2026-11-22 before the fixes here and awaits re-run; `oracle.yml` and `release.yml` have not run on GitHub yet | Re-run `nightly.yml` and run `oracle.yml` on GitHub |
| Publishing to crates.io, PyPI, CRAN | Planned | `cargo publish --dry-run` passed at M9 (D-074), not re-run | — | Maintainer decision |

## Verified guarantees

- Reading any of the spec's example files, TSV or JSON, without a panic, and
  getting a model plus findings with line, column and a link to the spec rule.
- `write(read(file)) == file` for those files (except non-string cells padded
  with spaces, D-056), and a stable canonical form
  (`mztab-m fmt`).
- The core crate has no dependencies, no `unsafe`, and no I/O.
- The command's exit codes (0 ok, 1 findings, 2 bad command line, 3 I/O).

## Current limitations

- **Findings and severities:** derived from this project's reading of a draft
  specification; codes, messages, and severities may change.
- **Agreement with jmzTab-m.** Structural/syntactic differences across the 23
  committed oracle outputs are explained in `expected-disagreements.tsv` and
  `DECISIONS.md`; semantic agreement with jmzTab-m `-s` has not been measured.
- **The Rust API.** Version 0.1.0, nothing published, no semver promise.
- **The JSON shape**, which follows the draft JSON schema.
- **The Python and R packages** on Windows (untested).

## Known issues and sharp edges

Draft issues for these and other open gaps are in
[docs/proposed-issues.md](docs/proposed-issues.md) for the
[issue tracker](https://github.com/Adafede/mztab-m-rs/issues).

## Tests, coverage and CI

| What | Result |
|---|---|
| Workspace tests (`./mk test`) | 196 unit/integration tests passed (including `tests/oracle.rs`), 2 skipped (`vocabulary` PSI-MS and UO `--ignored` tests, run via `./mk local:vocab`), and 95 doc tests passed (2026-11-28) |
| Line coverage (`./mk coverage`, cargo-llvm-cov) | 100.00% (9,366 of 9,366 lines, 1,206 of 1,206 functions) of the five `crates/*` packages and `benches/` (2026-11-28); bindings and fuzz targets are not measured; branch coverage is not measured |
| wasm32 tests (`./mk wasm`) | 159 tests pass across `mztab-m` (139), `mztab-m-obo` (6), `mztab-m-api` (11), `mztab-m-wasm` (3) (2026-11-28) |
| Full PR gates (`ci-core` steps + `mutants-diff`) | pass (`actions`, `shell`, `ratchet`, `fmt`, `tombi`, `typos`, `lint`, `lints-inherit`, `test-fast`, `doc`, `deny`, `machete`, `echoes`, `refquiem` vs `origin/main`, `wasm`, `local:demo`, `local:fuzz`, `MK_BASE=463adfb ./mk commits`, and `MK_BASE=463adfb ./mk mutants-diff` 6 caught, 1 unviable, 0 missed on 2026-11-28) |
| Full mutation run (`./mk mutants`) | pass locally on 2026-11-22 across all 1,726 workspace mutants (0 missed, 0 timeouts; run across slices locally due to host free-disk floor) |
| Nightly checks (`./mk ci-nightly-checks`) | `./mk coverage` (100.00%) and `./mk local:vocab` (PSI-MS `v4.2.17` + UO `v2026-10-12`) pass on 2026-11-28; full `powerset`, `miri`, and `outdated` passed on 2026-11-22 |
| Fuzzing (`cargo-fuzz`) | not run (compiles in `./mk ci-fast`) |
| Docs site & link check (`./mk site`) | pass (2026-11-28; findings freshness, mdBook, WASM demo, rustdoc `-D warnings`, `lychee --offline` 0 errors) |
| Python / R package tests (`./mk bindings`) | pass locally on macOS arm64 (`./mk bindings python` 7 unittest tests + doctests; `./mk bindings r` 38 testthat checks; `./mk local:bindings-deny` ok; `./mk local:r-check` `Status: OK`, 2026-11-28) |
| CI on GitHub | `CI Quality Gate`, `Bindings`, and `Docs and Demo Site` pass on `ubuntu-latest`; `Nightly` awaits scheduled run; `Oracle` and `Release` not yet run |

## Platforms and toolchains tested

- macOS 27.2.1 on Apple Silicon (arm64)
- Linux (`ubuntu-latest`, `x86_64`) via GitHub Actions (`ci.yml`, `bindings.yml`, `pages.yml`)
- Rust 1.100.0 (pinned in `rust-toolchain.toml`; also the MSRV),
  target `wasm32-unknown-unknown` through `wasm-bindgen-test-runner` 0.2.130
- Python 3.15 with maturin 1.16.0 (abi3-py3.9 wheel)
- R 4.6.2 with testthat

Windows has not been tested.

## Verified how

```sh
./mk ci
./mk ci-nightly-checks
MUTANTS_JOBS=2 ./mk mutants --file crates/mztab-m/src/validate/metadata.rs --file crates/mztab-m/src/validate/semantic.rs --file crates/mztab-m/src/validate/tables.rs
MUTANTS_JOBS=2 ./mk mutants -p mztab-m-api -p mztab-m-bench -p mztab-m-cli -p mztab-m-obo -p mztab-m-wasm
./mk site
./mk coverage
./mk bindings
uv lock --check
uv pip install .
uv sync --frozen
R CMD INSTALL --no-docs --library=target/rlib bindings/r
cargo clippy --manifest-path bindings/r/src/rust/Cargo.toml --all-targets -- -D warnings
cargo bench -p mztab-m-bench --bench throughput --no-run --locked
RUSTDOCFLAGS="--cfg docsrs -D warnings" cargo +nightly-2026-11-03 doc -p mztab-m --all-features --no-deps --locked
cargo build -p mztab-m-cli --release
target/release/mztab-m validate third_party/mzTab-M/examples/2.1/example_study_variable_group.mztab
target/release/mztab-m validate --cv target/vocab/psi-ms-v4.2.17.obo third_party/mzTab-M/examples/2.1/example_study_variable_group.mztab
target/release/mztab-m convert --to json -o study.json third_party/mzTab-M/examples/2.1/example_study_variable_group.mztab
target/release/mztab-m inspect third_party/mzTab-M/examples/2.1/example_study_variable_group.mztab
```
