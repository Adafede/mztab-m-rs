# mztab-m

Lossless reader, writer, and validator for [mzTab-M](https://github.com/HUPO-PSI/mzTab-M)
metabolomics files (TSV and optional JSCH JSON).

**Status: pre-`1.0` (0.1).** APIs, finding codes, and severities track the
pinned `2.1.0-M` specification draft (`cfc0e33`). `2.0.0-M` files are also read
and validated under 2.0 rules.

- `#![no_std]` + `alloc`, **zero runtime dependencies**, zero `unsafe`. Builds
  and tests on `wasm32-unknown-unknown`.
- No I/O, no global state: the caller supplies input bytes and vocabulary
  lookups.
- Never panics on malformed input. Readers return a typed `MzTab` model plus
  findings carrying stable codes (`MZT-S*`, `MZT-T*`, `MZT-X*`), severities,
  source locations, and pinned specification URLs.
- Lossless round trips: parsed values are 3-state `Cell<T>` (`Value`, `Null`,
  `Invalid(Raw)`) and `Decimal` preserves original lexemes, so writing an
  unmodified document reproduces its bytes.

## Quickstart

Read, validate across all three layers, and write back unchanged:

```rust
use mztab_m::{cv::NoTerms, parse, to_string, validate};

let text = "MTD\tmzTab-version\t2.1.0-M\nMTD\tmzTab-ID\tEXAMPLE\n";

let parsed = parse(text);
assert_eq!(
    parsed.mztab.metadata.id.as_ref().and_then(|c| c.value()).map(|t| t.as_str()),
    Some("EXAMPLE")
);

// Runs syntax, structure, and semantic layers (`NoTerms` holds no vocabulary).
let findings = validate::all(text, &validate::Config::default(), &NoTerms);
for finding in &findings {
    // e.g. "error[MZT-T009] document: a mandatory metadata field is missing: `assay[1]`"
    let _line = finding.to_string();
    let _spec = finding.code.spec_ref().to_string();
}
assert!(findings.has_errors(), "no assays, study variables or software yet");

assert_eq!(to_string(&parsed.mztab)?, text);
# Ok::<(), mztab_m::WriteError>(())
```

Override severities or disable individual codes:

```rust
use mztab_m::{Code, Severity, validate::Config};

let config = Config::default()
    .with_severity(Code::ColumnOrder, Severity::Error)
    .without(Code::CvUnused);
assert_eq!(config.severity_of(Code::CvUnused), None);
```

Stream a large file in chunks, retaining only the incomplete trailing line:

```rust
use mztab_m::{Event, StreamReader};

let mut reader = StreamReader::new();
let mut rows = 0;
for chunk in [&b"MTD\tmzTab-version\t2.1.0-M\nSFH\tSMF_ID\nSMF\t1\nSM"[..], b"F\t2\n"] {
    reader.push(chunk, &mut |event| {
        if matches!(event, Event::Smf(..)) {
            rows += 1;
        }
    });
}
reader.finish(&mut |_| {});
assert_eq!(rows, 2);
```

Read and write JSCH JSON (requires feature `json`):

```rust
# #[cfg(feature = "json")] {
use mztab_m::{json, parse};

let model = parse("MTD\tmzTab-version\t2.1.0-M\n").mztab;
let text = json::to_string(&model)?;
let back = json::parse(&text); // findings located by RFC 6901 JSON pointer
assert!(back.findings.is_empty());
# }
# Ok::<(), mztab_m::WriteError>(())
```

For real controlled-vocabulary checks, load OBO 1.4 files with
[`mztab-m-obo`](https://github.com/zamboni-lab/mztab-m-rs/tree/main/crates/mztab-m-obo)
and pass them to `validate::semantic` or `validate::all`. The CLI lives in
[`mztab-m-cli`](https://github.com/zamboni-lab/mztab-m-rs/tree/main/crates/mztab-m-cli).

## Features

| Feature | Default | Adds |
|---|---|---|
| `json` | off | `json::parse`, `json::parse_bytes`, `json::to_string`, `json::write`, `json::write_string`, `json::write_findings` |

## References

- [Findings reference](https://zamboni-lab.github.io/mztab-m-rs/findings.html): every `MZT-*` code, severity, spec anchor, and jmzTab-m mapping.
- [DECISIONS.md](https://github.com/zamboni-lab/mztab-m-rs/blob/main/DECISIONS.md): spec ambiguities and deviations from [jmzTab-m](https://github.com/lifs-tools/jmzTab-m).
- [DESIGN.md](https://github.com/zamboni-lab/mztab-m-rs/blob/main/docs/DESIGN.md): module layout, DAG, and invariants.
- [Documentation site](https://zamboni-lab.github.io/mztab-m-rs/) and [live browser demo](https://zamboni-lab.github.io/mztab-m-rs/demo/).

## License

MIT OR Apache-2.0.
