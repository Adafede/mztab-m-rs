<div class="site-hero">
  <img class="site-lockup-light" src="assets/mztab-m-rs-lockup-light-transparent.svg" alt="mztab-m-rs">
  <img class="site-lockup-dark" src="assets/mztab-m-rs-lockup-dark-transparent.svg" alt="mztab-m-rs">
</div>

# mztab-m-rs

Lossless parser, writer, three-layer validator, and TSV/JSON converter for
[mzTab-M](https://github.com/HUPO-PSI/mzTab-M) metabolomics files. One pure
Rust core drives the `mztab-m` command-line tool, Python and R bindings, and a
client-side WebAssembly validator.

<div class="site-actions">
  <a class="primary" href="demo/index.html">Live browser demo</a>
  <a href="quickstart.md">Command-line guide</a>
  <a href="findings.md">Findings reference</a>
  <a href="api/mztab_m/index.html">Rust API docs</a>
  <a href="llms.txt">llms.txt</a>
</div>

<div class="site-callout">

**Pre-1.0 draft status.** `mztab-m-rs` targets the unreleased HUPO-PSI mzTab-M
`2.1.0-M` draft (pinned at [`cfc0e33`](https://github.com/HUPO-PSI/mzTab-M/tree/cfc0e335d0402e5aebf45820f47d4ad0f510db11))
and validates `2.0.0-M` files under 2.0 rules. Nothing is published to
crates.io, PyPI, or CRAN yet. Every TSV example in the pinned specification
reads, streams, and validates without panicking; **15 of 24 files pass with
zero `error`-level findings** (see [Specification Example Corpus](corpus.md)).
Open spec readings are tracked in [Specification Decisions](decisions.md).

</div>

## Pick an interface

| Interface | Use when | Entry point |
|---|---|---|
| Browser (WebAssembly) | Quick file check with no install; files never leave the machine | [Live browser demo](demo/index.html) · [WebAssembly](wasm.md) |
| CLI (`mztab-m`) | Batch validation, CI checks, canonical formatting, TSV/JSON conversion | [Install](install.md) · [Command-line guide](quickstart.md) |
| Rust (`mztab-m`, `mztab-m-obo`) | Embedding parsing, streaming, or custom rules in `#![no_std]` + `alloc` Rust | [Rust Core (`mztab-m`)](library.md) |
| Python (`mztab_m`) | Scripts and notebooks (prototype, PyO3 `abi3`, Python 3.9+) | [Python (`mztab_m`)](python.md) |
| R (`mztabm`) | Metabolomics workflows on macOS and Linux (prototype, `extendr`) | [R (`mztabm`)](r.md) |

## Four ideas behind the design

- **Lossless, 3-state values (`Cell<T>`).** Every parsed cell is `Value(T)`,
  `Null`, or `Invalid(Raw)`. Malformed text keeps its exact bytes and
  `Decimal` keeps its original lexeme, so reading never aborts and writing an
  unmodified document reproduces the input byte for byte.
- **Three independent validation layers.** Run `syntax` (`MZT-S*`), `structure`
  (`MZT-T*`), and `semantic` (`MZT-X*`) separately or together. Every finding
  carries a stable code, default severity from its RFC 2119 requirement level,
  exact location (line/column/cell, JSON pointer, or model path), and a link to
  the pinned spec anchor.
- **One typed model for TSV and JSCH JSON.** Both formats read into and write
  from `MzTab`, including two-pass streaming JSON table decoding. Conversions
  refuse data that cannot round-trip unless you opt into `--lossy`.
- **Offline, reusable OBO 1.4 vocabularies.** No crate hits the network. Pass
  local OBO files such as `psi-ms.obo` or `uo.obo`; parse them once into
  `Vocabularies` (or `OwnedOntology`) when validating many files.

## For LLMs and coding agents

Every page on this site is also published as plain Markdown (replace `.html`
with `.md`). Start with [`llms.txt`](llms.txt) for a compact index and
invariants, or fetch [`llms-full.txt`](llms-full.txt) for the guides, bindings,
findings reference, design, and benchmarks in a single file.
