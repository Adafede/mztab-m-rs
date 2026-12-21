# Install

No packages are published to crates.io, PyPI, or CRAN yet. Everything builds
from source, or you can open the [Live Browser Demo](demo/index.html) to
validate and convert files directly in the browser without installing anything.

## Command-line tool (`mztab-m`)

Requires Rust `>= 1.100.0`. `rustup` automatically selects the pinned
toolchain from `rust-toolchain.toml`.

```sh
git clone --recurse-submodules https://github.com/zamboni-lab/mztab-m-rs
cd mztab-m-rs
cargo install --path crates/mztab-m-cli --locked
mztab-m --version
```

`--recurse-submodules` fetches the pinned HUPO-PSI specification examples and
reference oracle under `third_party/`.

## Rust libraries

Depend on the repository directly in `Cargo.toml`:

```toml
[dependencies]
mztab-m = { git = "https://github.com/zamboni-lab/mztab-m-rs" }
# Optional zero-copy / owned OBO 1.4 vocabulary reader:
mztab-m-obo = { git = "https://github.com/zamboni-lab/mztab-m-rs" }
```

Enable the optional `json` feature on `mztab-m` for JSCH JSON reading, writing,
and JSON finding output:

```toml
mztab-m = { git = "https://github.com/zamboni-lab/mztab-m-rs", features = ["json"] }
```

## Python, R & WebAssembly

- **Python (`mztab_m`, Python 3.9+, macOS/Linux/Windows):** from the repo root,
  run `uv pip install .` or `pip install .`. See [Python (`mztab_m`)](python.md).
- **R (`mztabm`, macOS/Linux only, Rust `>= 1.100`):** run
  `R CMD INSTALL bindings/r` or `devtools::install("bindings/r")`. See
  [R (`mztabm`)](r.md) for `RUSTUP_TOOLCHAIN` notes on source tarballs.
- **WebAssembly (`mztab-m-wasm`):** run `./mk demo` to build the browser module
  and `./mk wasm` to test it. See [WebAssembly (`mztab-m-wasm`)](wasm.md).

## Controlled vocabularies (offline)

`mztab-m-rs` never accesses the network. For semantic checks against real term
hierarchies, download local OBO 1.4 files:

- PSI-MS (`psi-ms.obo`): [HUPO-PSI/psi-ms-CV](https://github.com/HUPO-PSI/psi-ms-CV) (tested against `v4.2.17`).
- Units (`uo.obo`): [bio-ontology-research-group/unit-ontology](https://github.com/bio-ontology-research-group/unit-ontology).
- Additional ontologies used in mzTab-M metadata: `bto.obo`, `chmo.obo`,
  `msio.obo`, `obi.obo`, and `stato.obo`.

Pass one or more files with `--cv` in the CLI, or read their text and pass it
to `Ontology::parse`, `OwnedOntology::parse`, or `Vocabularies`.
