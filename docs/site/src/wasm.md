# WebAssembly (`mztab-m-wasm`)

Client-side `wasm-bindgen` bindings over `mztab-m-api`, powering the
[Live Browser Demo](demo/index.html). Tested on `wasm32-unknown-unknown` with
`wasm-bindgen-test`; not published to npm yet.

```js
import init, { Vocabularies, convert } from "./pkg/mztab_m_wasm.js";

await init();
const vocab = new Vocabularies([oboText]); // parse OBO once, reuse across files
const findings = JSON.parse(vocab.validate(fileBytes, "study.mztab"));
console.log(vocab.len(), vocab.term_count(), findings.length);

const jsonText = convert(fileBytes, "json", "study.mztab", false);
vocab.free(); // release linear memory when replacing or discarding vocabularies
```

## Exports

- `new Vocabularies(obos: string[])` — parses OBO 1.4 texts once. Methods:
  `len()`, `is_empty()`, `term_count()`,
  `validate(input: Uint8Array, name?: string) -> string`, `free()`.
- `validate(input: Uint8Array, obos: string[], name?: string) -> string` —
  one-shot validation when vocabularies are not reused.
- `convert(input: Uint8Array, to: "json" | "tsv", name?: string, lossy: boolean) -> string` —
  throws a string error if conversion fails (for example, non-schema content
  when `lossy` is `false`).

Both `validate` functions sniff TSV vs JSON from `name` and leading `{` and
return a JSON string matching the single-file
[JSON findings schema](quickstart.md#json-findings-schema).

## Build and test

From a repository checkout:

```sh
./mk wasm   # run wasm-bindgen-test in headless Node/browser
./mk demo   # build crates/mztab-m-wasm/www/pkg (wasm-release + wasm-opt -Oz)
```
