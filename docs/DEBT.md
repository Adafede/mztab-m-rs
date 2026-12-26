# Technical Debt & Ratchet Ledger

Every lint suppression, duplicate-dependency skip, echoes/coverage ratchet
exception, or mutation exclusion in this repository is recorded here with its
reason and the condition under which it can go. The reasons are copied from
the `reason = "..."` in the code; keep the two in sync.

The workspace `deny.toml` has no duplicate-dependency skips or advisory ignores,
and there are no `refquiem: allow` markers. `.cargo/mutants.toml` carries two
`exclude_re` rules for performance-only JSON decode hints, and
`bindings/r/src/rust/deny.toml` mirrors `deny.toml` with two documented
`extendr-api 0.9.0` transitive exceptions; all are listed below.

## Active exceptions

| Location | Lint | Reason | Removal condition |
|---|---|---|---|
| `.cargo/mutants.toml` (`exclude_re`) | `cargo-mutants` (`needs_(key\|str)`) | `` `needs_key` and `needs_str` say which JSON strings are worth decoding; asking for more only costs time `` | Never (behavioral equivalence; performance-only hint) |
| `bindings/r/src/rust/deny.toml` | `RUSTSEC-2024-0436` (`paste 1.0.15`), `duplicate` `syn@2.0.119` | Pulled transitively by `extendr-api 0.9.0` and `extendr-macros 0.9.0` vs `readonly 0.2.14` | When `extendr-api` drops `paste` and aligns on `syn 3` |
| `crates/mztab-m/src/id.rs` `IndexMap::get_or_insert_default` | `clippy::indexing_slicing` | `` `at` was just returned by `binary_search_by`, so it is in bounds `` | A non-indexing way to return the slot without a second lookup |
| `crates/mztab-m/src/read/event.rs` `Event` | `clippy::large_enum_variant` | Events are consumed one at a time; boxing rows would cost an allocation per row | If a benchmark shows boxing is free |
| `crates/mztab-m/tests/cv_rules.rs` (crate) | `clippy::expect_used` | test helpers | Test code; stays |
| `crates/mztab-m/tests/json/main.rs` (crate) | `clippy::expect_used` | test helpers | Test code; stays |
| `crates/mztab-m/tests/oracle.rs` (crate) | `clippy::expect_used` | test setup: unreadable oracle files are a broken checkout | Test code; stays |
| `crates/mztab-m/tests/reader.rs` (crate) | `clippy::expect_used` | test helpers: a missing corpus file is a setup error, not a finding | Test code; stays |
| `crates/mztab-m/tests/rules.rs` (crate) | `clippy::expect_used`, `clippy::indexing_slicing` | test helpers edit a known document; a miss is a broken test | Test code; stays |
| `crates/mztab-m/tests/rules.rs` `cases` | `clippy::too_many_lines` | One line per code | Test data; stays |
| `crates/mztab-m/tests/rules.rs` `more_cases` | `clippy::too_many_lines` | One line per branch | Test data; stays |
| `crates/mztab-m/tests/semantic.rs` (crate) | `clippy::expect_used` | test helpers | Test code; stays |
| `crates/mztab-m/tests/writer.rs` (crate) | `clippy::expect_used` | test helpers: a fixture that does not parse is a setup error | Test code; stays |
| `crates/mztab-m-api/tests/vocabulary.rs` (crate) | `clippy::expect_used` | test helpers | Test code; stays |
| `crates/mztab-m-wasm/src/lib.rs` `validate` | `clippy::needless_pass_by_value` | wasm-bindgen passes JS string arrays and options by value | Stays while wasm-bindgen requires it |
| `crates/mztab-m-wasm/src/lib.rs` `convert` | `clippy::needless_pass_by_value` | wasm-bindgen passes `Option<String>` by value | Stays while wasm-bindgen requires it |
| `crates/mztab-m-wasm/src/lib.rs` `Vocabularies::new` | `clippy::needless_pass_by_value` | wasm-bindgen passes JS string arrays by value | Stays while wasm-bindgen requires it |
| `crates/mztab-m-wasm/src/lib.rs` `Vocabularies::len` | `clippy::missing_const_for_fn` | `` `#[wasm_bindgen]` rejects `const fn` `` | Stays while wasm-bindgen rejects `const fn` |
| `crates/mztab-m-wasm/src/lib.rs` `Vocabularies::is_empty` | `clippy::missing_const_for_fn` | `` `#[wasm_bindgen]` rejects `const fn` `` | Stays while wasm-bindgen rejects `const fn` |
| `crates/mztab-m-wasm/src/lib.rs` `Vocabularies::validate` | `clippy::needless_pass_by_value` | wasm-bindgen passes `Option<String>` by value | Stays while wasm-bindgen requires it |
| `bindings/r/src/rust/src/lib.rs` (crate) | `clippy::needless_pass_by_value`, `clippy::used_underscore_binding` | `#[extendr]` passes R vectors by value and names bindings with underscores | Stays while extendr requires it |
| `bindings/r/src/rust/src/lib.rs` `count_robj` | `clippy::cast_precision_loss` | guarded to <= 2^53, where R double represents integer counts exactly | Stays while extendr lacks u64 scalar conversion |
| `bindings/r/src/rust/src/lib.rs` `mztabm_write`, `mztabm_write_file` | `clippy::too_many_arguments` | extendr FFI mirrors DocumentInput | Stays while extendr exposes flat positional arguments |
| `bindings/python/src/lib.rs` `write`, `write_file` | `clippy::too_many_arguments` | Python keyword API mirrors DocumentInput | Stays while the Python API exposes flat keyword arguments |
| `benches/benches/heap.rs` (crate) | `clippy::print_stdout` | the bench prints its report table | Bench output; stays |
| `benches/benches/heap.rs` (missing corpus) | `clippy::expect_used` | benchmark setup: missing corpus file means submodule is uninitialized | Stays |
| `benches/benches/heap.rs` `measure_json_and_stream` | `clippy::expect_used` | every benchmark fixture is a valid JSON-writable document | Stays |
| `benches/src/lib.rs` `synthetic_chemistry_and_stats_are_consistent` | `clippy::too_many_lines` | one row walk checks abundances, statistics and m/z together | Test code; stays |
| `benches/benches/heap.rs` `row` | `clippy::cast_precision_loss` | a ratio for display | Stays |
| `benches/benches/throughput.rs` (missing corpus) | `clippy::expect_used` | benchmark setup: missing corpus file means submodule is uninitialized | Stays |
| `benches/benches/throughput.rs` (`json_text` setup) | `clippy::expect_used` | every benchmark fixture is a valid JSON-writable document | Stays |
| `.tombi.toml` `[[overrides]]` for `bacon.toml` | tombi schema lint disabled (formatting still checked) | bacon publishes its JSON schema only on dystroy.org, which offline and sandboxed runs cannot reach, and neither the bacon crate nor its repository carries a copy | When a version-pinned copy of the schema is reachable from a host the gates can use |
| `mk.local` `task_miri` | `miri` gate override (`mztab-m --lib` and `mztab-m-obo`) | Workspace forbids `unsafe_code`; `mztab-m-cli` spawns subprocesses unsupported by Miri and the 35 MB corpus / 2,000-case proptests exceed nightly time budgets under Miri | If Miri becomes fast enough for the corpus and proptests and `mztab-m-cli` is scoped via `MIRI_PACKAGES` |

## Intentional exceptions

| Item | Exception | Justification |
|---|---|---|
| `crates/mztab-m/src/lib.rs` | Flat crate-root `pub use` exports and `pub(crate) use spec_commit` | Deliberate curated public entry point hiding internal module layout (`AGENTS.md` / design boundary) and macro scoping |
| `crates/mztab-m/Cargo.toml` | Optional `json` feature flag | Keeps the default `mztab-m` build zero-dependency while gating the JSON parser, writer, and schema |
| `crates/mztab-m-api` | Intermediate application crate between core/OBO and adapters | Shared stateless text-in/text-out API for `mztab-m-cli`, `mztab-m-wasm`, Python, and R adapters (DECISIONS D-076) |
| `crates/*/Cargo.toml` | Explicit path dependencies on sibling workspace crates | Required by `bindings/r/bootstrap.R`, which rejects `.workspace = true` inside `[dependencies]` when assembling the standalone R tarball |
| `Cargo.lock` | Dev-only duplicate `syn` version (`criterion 0.8`) | Bench dev-dependency only (`criterion 0.8` -> `ciborium` -> `half` -> `zerocopy-derive`); zero runtime duplicate dependency versions (`DECISIONS D-073`) |
