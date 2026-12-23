# mztab-m-api

**Internal crate.** Shared by the `mztab-m` CLI, Python, R, and WebAssembly
front ends so format sniffing, reading, validation, conversion, and output
formatting behave identically everywhere. No semver stability guarantee.

Built on [`mztab-m`](https://github.com/zamboni-lab/mztab-m-rs/tree/main/crates/mztab-m)
and [`mztab-m-obo`](https://github.com/zamboni-lab/mztab-m-rs/tree/main/crates/mztab-m-obo);
`#![no_std]` + `alloc`.

## Main operations

- **Reading & writing:** `read`, `read_borrowed`, `write`, `convert`, `canonical`, `Format::sniff`, `Format::resolve`.
- **One-shot validation:** `check`, `validate`, `validate_json`, `findings_json`.
- **Reusable vocabularies:** `Vocabularies::parse(&[&str])` wraps `OwnedOntology` values for `check_with`, `validate_with`, `validate_json_with`, and `batch_findings_json`.
- **Documents as columns:** `parse_document` returns metadata pairs and each table as named columns of text; `write_document` and `write_document_to` take the same shape back, and `DocumentStreamWriter` writes one table at a time from typed columns. `parse_param` and `format_param` handle one parameter.
- **Inspection & catalog:** `inspect`, `facts`, `facts_json`, `codes`, `vocabulary_size`.

## Quickstart

One-shot check returning flat `Record` values:

```rust
use mztab_m_api::{Format, Layer, Settings, check};

let text = b"MTD\tmzTab-version\t2.1.0-M\nMTD\tmzTab-ID\tx\n";
let settings = Settings::default().layer(Layer::Structure);
let records = check(text, Format::Tsv, &[], &settings);
assert!(records.iter().any(|r| r.code == "MZT-T009"), "missing fields");
```

Reuse parsed OBO vocabularies across multiple files:

```rust
use mztab_m_api::{Format, Settings, Vocabularies, batch_findings_json, read_borrowed, validate_with};

let vocab = Vocabularies::parse(&["ontology: ms\n\n[Term]\nid: MS:1000031\nname: instrument model\n"]);
let doc = b"MTD\tmzTab-version\t2.1.0-M\nMTD\tmzTab-ID\tAPI-1\n";
let parsed = read_borrowed(doc, Format::Tsv);
let findings = validate_with(&parsed, &Settings::default(), &vocab);
let json = batch_findings_json(&[("study.mztab", &findings)]);
assert!(json.starts_with("[{\"file\":\"study.mztab\",\"findings\":["));
```

Read, validate, and serialize canonical JSON:

```rust
use mztab_m_api::{Format, Settings, read, validate, write};

let tsv = "MTD\tmzTab-version\t2.1.0-M\nMTD\tmzTab-ID\tAPI-1\n";
let parsed = read(tsv.as_bytes(), Format::Tsv);
let findings = validate(&parsed, &Settings::default(), &[]);
assert!(findings.has_errors(), "mandatory fields missing");
let (json_text, _) = write(&parsed.mztab, Format::Json, false)?;
assert!(json_text.contains("\"mzTab-ID\":\"API-1\""));
# Ok::<(), mztab_m_api::Error>(())
```
