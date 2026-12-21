# mztab-m-obo

[OBO 1.4](https://owlcollab.github.io/oboformat/doc/GO.format.obo-1_4.html)
vocabularies (such as `psi-ms.obo` and `uo.obo`) as a
[`TermLookup`](https://zamboni-lab.github.io/mztab-m-rs/api/mztab_m/cv/trait.TermLookup.html)
for semantic validation in
[`mztab-m`](https://github.com/zamboni-lab/mztab-m-rs/tree/main/crates/mztab-m).

- `#![no_std]` + `alloc`, depends only on `mztab-m`, zero `unsafe`.
- Offline and pure: parses caller-supplied text and never touches the disk or network.
- Two storage forms:
  - `Ontology<'a>`: zero-copy, borrowing term names and synonyms directly from the input `&str` (keeping OBO backslash escapes verbatim).
  - `OwnedOntology`: `'static` flat sorted `u32`-indexed arena suitable for caching across files or FFI boundaries.

## Quickstart

Parse a borrowed ontology and query hierarchy/version metadata:

```rust
use mztab_m::cv::TermLookup;
use mztab_m_obo::Ontology;

let obo = "data-version: 4.1.195\n\n\
           [Term]\nid: MS:1000031\nname: instrument model\n\n\
           [Term]\nid: MS:1000483\nname: Thermo Fisher Scientific instrument model\n\
           is_a: MS:1000031 ! instrument model\n";
let ms = Ontology::parse(obo);
assert!(ms.covers("MS"));
assert!(ms.is_descendant("MS:1000483", "MS:1000031"));
assert_eq!(ms.version("MS"), Some("4.1.195"));
```

Store a parsed vocabulary without retaining the source buffer (`OwnedOntology`):

```rust
use mztab_m::cv::TermLookup;
use mztab_m_obo::OwnedOntology;

let text = String::from("ontology: ms\n\n[Term]\nid: MS:1000031\nname: instrument model\n");
let ms = OwnedOntology::parse(&text).cover("PSI-MS");
drop(text);
assert!(ms.covers("MS") && ms.covers("PSI-MS"));
assert_eq!(ms.len(), 1);
```

Validate a parsed document against an ontology and write it back unchanged:

```rust
use mztab_m::{parse, to_string, validate};
use mztab_m_obo::Ontology;

let obo = "ontology: ms\n\n\
           [Term]\nid: MS:1001833\nname: quantitation analysis summary\n\n\
           [Term]\nid: MS:1001834\nname: LC-MS label-free quantitation analysis\n\
           is_a: MS:1001833 ! quantitation analysis summary\n";
let ms = Ontology::parse(obo);

let mztab = "MTD\tmzTab-version\t2.1.0-M\n\
             MTD\tquantification_method\t[MS, MS:1001834, LC-MS label-free quantitation analysis, ]\n";
let parsed = parse(mztab);
let findings = validate::semantic(&parsed.mztab, &validate::Config::default(), &ms);
assert!(findings.iter().any(|f| f.code.id() == "MZT-X001"), "MS CV not declared");
assert_eq!(to_string(&parsed.mztab)?, mztab);
# Ok::<(), mztab_m::WriteError>(())
```

Combine multiple vocabularies as a slice (`&[&psi_ms, &uo]`); each lookup is
queried in order for the prefixes it covers.
