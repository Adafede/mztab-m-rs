# Golden files

`psi-ms.txt`, `uo.txt`, `bto.txt`, `chmo.txt`, `msio.txt`, `obi.txt`, and
`stato.txt` hold the semantic findings for every spec example validated against
the pinned vocabulary releases (`DECISIONS.md` D-077, D-079, D-084).
They are written by `tests/vocabulary.rs`, which needs the vocabulary files:
`./mk local:vocab` downloads them and runs the tests. To rewrite all golden
files after an intended change:

```sh
BLESS=1 ./mk local:vocab
```

To rewrite a single vocabulary golden (for example `psi-ms.txt`):

```sh
BLESS=1 PSI_MS_OBO=target/vocab/psi-ms-v4.2.17.obo \
  cargo test -p mztab-m-api --test vocabulary --locked -- --ignored psi_ms
```
