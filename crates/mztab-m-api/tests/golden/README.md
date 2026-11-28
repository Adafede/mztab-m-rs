# Golden files

`psi-ms.txt` and `uo.txt` hold the semantic findings for every spec example
validated against PSI-MS 4.2.17 (DECISIONS D-077) and UO 2026-10-12 (D-079).
They are written by `tests/vocabulary.rs`, which needs the vocabulary files:
`./mk local:vocab` downloads them and runs the tests. To rewrite after an
intended change:

```sh
BLESS=1 PSI_MS_OBO=target/vocab/psi-ms-v4.2.17.obo UO_OBO=target/vocab/uo-v2026-10-12.obo \
  cargo test -p mztab-m-api --test vocabulary --locked -- --ignored
```
