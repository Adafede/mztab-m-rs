# Running the tools in a sandboxed session

Outside a sandbox, `./mk setup` and the commands in [AGENTS.md](../../AGENTS.md)
are enough. In a sandbox (read-only `~/.cargo`, `~/.rustup` or `~/.cache`,
or a filtered network), read this first.

## Before `./mk`

1. The pinned toolchain is the `channel` in `rust-toolchain.toml`. Check
   that it is installed:

   ```sh
   rustup run "$(sed -n 's/^channel = "\(.*\)"$/\1/p' rust-toolchain.toml)" rustc --version
   ```

   If `~/.rustup` is read-only, a human has to run
   `rustup toolchain install`; `./mk setup` stops at that step.
2. `./mk setup` needs `cargo-binstall` on `PATH`. Without it, setup stops
   with "cargo-binstall is required". Install the prebuilt binary from its
   GitHub release (`cargo-binstall-<target>.tgz`) into `~/.cargo/bin`.
   When binstall cannot use the GitHub API, it builds the tools from
   source: about 10 minutes, slow but working.
3. With a read-only `~/.cargo`, put the tools under `target/`, ahead of
   anything in `~/.cargo/bin`, which may hold older versions that
   `./mk tools` rejects:

   ```sh
   cat > target/env.sh <<'SH'
   export CARGO_HOME="$PWD/target/.cargo-home"
   export PATH="$PWD/target/tools/bin:$CARGO_HOME/bin:$PATH"
   SH
   source target/env.sh
   ```

   `./mk setup` installs pinned tools under `$MK_TOOLS_DIR` (by default
   `$CARGO_HOME/mk-tools/<tool>/<ver>/bin`), and `./mk` puts each tool's
   directory on `PATH` itself. If another checkout already has these tools
   in its `target/`, put that checkout's two directories on `PATH` instead;
   `./mk tools` checks the versions either way.
4. Clone with submodules (`git submodule update --init`). If the clone is
   shallow, run `git fetch --unshallow`: `./mk refquiem` needs the full
   history.

## Network

- Crates: `index.crates.io` and `static.crates.io`.
- `deny` and `audit` fetch the RustSec advisory database from `github.com`.
  Without it they fail, which says nothing about the code.
- `./mk setup` downloads tombi and shellcheck from GitHub release assets.
- tombi reads SchemaStore schemas from `www.schemastore.org`, and
  nextest's schema from `raw.githubusercontent.com` (pinned in
  `.tombi.toml`). bacon's schema is only on `dystroy.org`, so `bacon.toml`
  is not schema-linted. `tombi format` may still print a warning about it,
  which does not fail the gate.
- Python builds with `uv` need `UV_CACHE_DIR` set to a writable directory.
  `./mk bindings python` installs maturin from PyPI.
- `R CMD check` tries `cloud.r-project.org` for its incoming checks.
  Refused connections there do not change the result.

## R

- `./mk bindings r` and `./mk local:r-check` need R (`R`, `Rscript`) and
  `testthat`. On Debian or Ubuntu: `apt-get install r-base-core
  r-cran-testthat`.
- R builds the package from a tarball outside the repository, so `./mk`
  sets `RUSTUP_TOOLCHAIN` from `rust-toolchain.toml`, and `LC_ALL=C.UTF-8`
  when the locale is not UTF-8. To run `R CMD INSTALL` by hand, do the
  same.
- The extendr build script reads R's version when it first runs. If R was
  installed after a failed build, run `cargo clean -p extendr-ffi -p
  extendr-api` in `bindings/r/src/rust`.

## Other

- Commits are signed by the user's git config. Where the signing agent is
  not reachable from the sandbox, commit outside it.
- `./mk ci-fast` takes about 3–4 minutes on an M1 Pro (wasm alone about
  100 s). `./mk mutants-diff` worked as is in a Linux cloud container. On
  macOS its `mktemp` and memory guard have misbehaved in the sandbox; run
  it by hand there (`cargo mutants --in-diff … --jobs 2 --timeout 240`).
- Run `cargo fuzz` with `--target aarch64-apple-darwin` when the installed
  cargo-fuzz is an x86_64 build.
- The jmzTab-m oracle workflow (`.github/workflows/oracle.yml`) needs JDK 25
  and Maven. One dependency (`ols-client`) is served only by
  `www.ebi.ac.uk`, so the build fails where that host is filtered. Its
  committed outputs live in `crates/mztab-m/tests/oracle/`.
