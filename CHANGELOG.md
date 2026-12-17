# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html)
once `1.0.0` is reached (pre-`1.0` early development).

## [Unreleased]

### Added

- `mztab-m-api`: `Format::resolve`, `Settings::parse`, `Settings::named_layer`,
  `canonical` and `inspect`, so every front end shares one implementation
  (D-088).
- Cross-binding parity cases (`bindings/parity/cases.tsv`) checked by the Rust
  facade, Python and R test suites (D-088).

- Pure `#![no_std]` + `alloc`, zero-dependency core crate (`mztab-m`) supporting
  whole-document and streaming TSV reading (`parse`, `parse_bytes`, `StreamReader`),
  byte-exact round-trip writing (`write`, `to_string`), three-layer validation
  (`validate::syntax`, `validate::structure`, `validate::semantic`, `validate::all`),
  and optional `json` feature support targeting the pinned HUPO-PSI mzTab-M 2.1 draft
  (`e66c19e`) plus 2.0.0-M compatibility.
- Zero-copy OBO 1.4 term lookup crate (`mztab-m-obo`) with `is_a` and `part_of`
  ancestor traversal and exact-synonym matching.
- Shared text-in/text-out operations crate (`mztab-m-api`) and `mztab-m` CLI
  (`validate`, `fmt`, `convert`, `inspect`).
- Browser validator demo (`mztab-m-wasm`, WebAssembly) with local validation,
  conversion, and a bundled example file.
- Prototype Python (`mztab-m`) and R (`mztabm`) bindings built from source.
- Criterion throughput and dhat heap benchmarks (`benches/`) and `cargo-fuzz`
  targets (`fuzz/`).
- Generated validation findings reference (`docs/findings.md`) from `Code::ALL`,
  mdBook documentation site, and automated GitHub Pages deployment.

### Changed

- Python binding: no `extension-module` feature, `build.rs` or
  `pyo3-build-config`; maturin handles linking (D-087).
- Reader: a line that renders back to its source is no longer hashed;
  the FNV-1a fingerprint is computed only for lines kept verbatim
  (D-089).

### Fixed

- README no longer claims the library "passes on every example file in the
  specification": the corpus test now also writes `docs/corpus.md`, a
  per-file count of `error`/`warning`/`info` findings on the pinned examples,
  and the README links it and notes that some default severities were
  calibrated against those examples.
- `tests/oracle/expected-disagreements.tsv` header no longer says the spec
  settles each row in our favour; many cited DECISIONS.md entries are still
  PROPOSED or OPEN.
- `./mk tombi` no longer depends on nexte.st or dystroy.org: nextest's
  schema is pinned to the cargo-nextest release, and `bacon.toml` is not
  schema-linted.
- R package: `./mk` builds and checks it with the pinned toolchain and,
  where needed, a UTF-8 locale. The installed library is stripped of the
  Rust standard library's debug info (8.1 MB to about 3 MB). `R CMD check`
  reports `Status: OK`.
