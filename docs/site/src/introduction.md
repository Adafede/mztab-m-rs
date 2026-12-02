# mztab-m-rs

Read, write, validate, and convert
[mzTab-M](https://github.com/HUPO-PSI/mzTab-M) files: the HUPO-PSI / MSI
exchange format for mass-spectrometry-based metabolomics results.

- **Browser demo:** [Live Browser Demo](demo/index.html) — runs client-side
  in WebAssembly without uploading files.
- **Validation codes:** [Validation Findings Reference](findings.md) — every
  `MZT-*` code with severity, meaning, and pinned spec anchor.
- **Rust API:** [`mztab-m`](api/mztab_m/index.html) |
  [`mztab-m-obo`](api/mztab_m_obo/index.html) |
  [`mztab-m-api`](api/mztab_m_api/index.html) |
  [`mztab-m-cli`](api/mztab_m_cli/index.html)

## Overview

`mztab-m-rs` targets the pinned HUPO-PSI mzTab-M `2.1.0-M` draft (`e66c19e`)
and validates `2.0.0-M` files under 2.0 rules across three layers: syntax
(`MZT-S*`), structure (`MZT-T*`), and controlled-vocabulary semantics (`MZT-X*`).

- **Core (`mztab-m`):** `#![no_std]` + `alloc`, zero dependencies, no I/O,
  whole-document and streaming TSV readers, byte-exact round-trip writer, and
  optional `json` feature.
- **Vocabulary (`mztab-m-obo`):** Zero-copy OBO 1.4 term lookup (`is_a` and
  `part_of` traversal, exact synonyms).
- **CLI & bindings:** `mztab-m` CLI (`mztab-m-cli`), shared `mztab-m-api`,
  WebAssembly demo (`mztab-m-wasm`), and prototype Python (`mztab_m`) and R
  (`mztabm`) packages.
- **Specification & architecture:** See [Spec Decisions](decisions.md),
  [Design](design.md), and [Benchmarks](benchmarks.md).
