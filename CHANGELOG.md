# Changelog

Notable changes to `mztab-m-rs`. Format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versioning follows
[Semantic Versioning](https://semver.org/spec/v2.0.0.html) once `1.0.0` is
released (currently pre-`1.0`).

## [Unreleased]

### Added

- Pure `#![no_std]` + `alloc`, zero-dependency core crate (`mztab-m`) supporting
  whole-document and streaming TSV reading (`parse`, `parse_bytes`, `StreamReader`),
  byte-exact round-trip writing (`write`, `to_string`), three-layer validation
  (`validate::syntax`, `validate::structure`, `validate::semantic`, `validate::all`),
  and optional `json` feature targeting the pinned HUPO-PSI mzTab-M 2.1 draft
  (`e66c19e`) plus `2.0.0-M` compatibility.
- Zero-copy (`Ontology<'a>`) and owned (`OwnedOntology`) OBO 1.4 term lookup in
  `mztab-m-obo`, with `is_a` / `part_of` traversal and exact-synonym matching.
- Shared `mztab-m-api` crate (`Format::resolve`, `Settings::parse`,
  `Settings::named_layer`, `canonical`, `inspect`, `Vocabularies`, `check_with`,
  `validate_with`, `validate_json_with`, `batch_findings_json`) and
  cross-binding parity cases (`bindings/parity/cases.tsv`, D-088).
- `mztab-m` CLI (`validate` single-file and multi-file batch sharing parsed
  OBO vocabularies, `fmt`, `convert`, `inspect`).
- Browser validator demo (`mztab-m-wasm`, WebAssembly) with cached
  `Vocabularies`, local validation/conversion, and bundled example file.
- Prototype Python (`mztab_m`) and R (`mztabm`) bindings with reusable
  `Vocabularies` / `vocabularies()`.
- Numerical, adduct, boolean, and m/z-RT validation rules (`D-090`–`D-095`):
  `MZT-T042` (`MassToCharge`), `MZT-T043` (`RetentionTimeRange`), zero
  stoichiometry/charge adduct rejection, `i64` nativeID `databasekey` bounds,
  `mzTab-version = null` as missing (`MZT-T009`), and `Decimal::to_finite_f64`.
- Criterion throughput and `dhat` heap benchmarks (`benches/`), `cargo-fuzz`
  targets (`fuzz/`), generated findings reference (`docs/findings.md`), mdBook
  site with `llms.txt` / `llms-full.txt` / `.md` mirrors, and GitHub Pages
  deployment.

### Changed

- JSON table decoding now runs in two streaming passes (`TableScanBuilder` +
  row-by-row `ArrayScanner` with `ParsePool`) without materializing a full
  table DOM, and `json::parse` borrows unescaped strings directly from input.
- Python binding: dropped `extension-module`, `build.rs`, and
  `pyo3-build-config`; `maturin` handles linking (D-087).
- Reader: FNV-1a line fingerprints are computed only for lines kept verbatim
  (D-089).

### Fixed

- README and `docs/corpus.md` report exact per-file finding counts on the
  pinned spec examples instead of claiming all examples pass without errors.
- `tests/oracle/expected-disagreements.tsv` header reflects that several cited
  `DECISIONS.md` entries remain `PROPOSED` or `OPEN`.
- `./mk tombi` pins nextest's schema to the `cargo-nextest` release and skips
  unreachable `bacon.toml` schema linting.
- R package builds with the pinned toolchain and UTF-8 locale, strips Rust
  stdlib debug info (8.1 MB -> ~3 MB), and passes `R CMD check` (`Status: OK`).
