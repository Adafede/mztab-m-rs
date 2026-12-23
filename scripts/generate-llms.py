#!/usr/bin/env python3
"""Emit raw Markdown mirrors, llms.txt, and llms-full.txt into the built site."""

import importlib.util
import os
import re
import sys

SITE_BASE = "https://zamboni-lab.github.io/mztab-m-rs/"
REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SITE_SRC = os.path.join(REPO_ROOT, "docs", "site", "src")
SUMMARY_PATH = os.path.join(SITE_SRC, "SUMMARY.md")

INCLUDE_RE = re.compile(r"\{\{#include\s+([^}]+)\}\}")
SUMMARY_LINK_RE = re.compile(r"^\s*(?:-\s+)?\[([^\]]+)\]\(([^)]+\.md)\)\s*$")
SITE_HERO_RE = re.compile(r'<div class="site-hero">.*?</div>\s*', re.DOTALL)
SITE_ACTIONS_RE = re.compile(r'<div class="site-actions">.*?</div>\s*', re.DOTALL)
CALLOUT_BLOCK_RE = re.compile(r'<div class="site-callout">\s*(.*?)\s*</div>\s*', re.DOTALL)
LLMS_URL_RE = re.compile(re.escape(SITE_BASE) + r"([^\s)#]+)")

FULL_BUNDLE = [
    "introduction.md",
    "install.md",
    "quickstart.md",
    "library.md",
    "library-obo.md",
    "library-api.md",
    "python.md",
    "r.md",
    "wasm.md",
    "findings.md",
    "design.md",
    "benchmarks.md",
]

LLMS_TXT = """# mztab-m-rs

> Lossless parser, writer, three-layer validator, and TSV/JSON converter for HUPO-PSI mzTab-M metabolomics files (`2.1.0-M` draft pinned at `cfc0e33` plus `2.0.0-M` compatibility). Runs identically in `#![no_std]` + `alloc` Rust (zero dependencies), the `mztab-m` CLI, Python, R, and WebAssembly.

## Key invariants

- Core crate `mztab-m` is `#![no_std]` + `alloc`, zero runtime dependencies, zero `unsafe`, zero I/O.
- Readers never panic or abort on malformed input; they return a typed `MzTab` model plus `Findings` carrying stable `MZT-S*` (syntax), `MZT-T*` (structure), and `MZT-X*` (semantic) codes, locations, and pinned spec URLs.
- Every parsed field is a 3-state `Cell<T>` (`Value(T)`, `Null`, `Invalid(Raw)`) and `Decimal` preserves exact lexemes; writing an unmodified parsed document reproduces the input byte for byte.
- JSON support (feature `json`, enabled in CLI/API/bindings) decodes table rows in two streaming passes (`TableScanBuilder` + row-by-row `ArrayScanner` with `ParsePool`) without materializing a full table DOM; `json::parse` borrows unescaped strings from input.
- Controlled-vocabulary checks are strictly offline (OBO 1.4 text via `mztab-m-obo`: borrowed `Ontology<'a>` or reusable `OwnedOntology`); no crate makes network requests.
- `Vocabularies` (API, Python, R, WASM) and `mztab-m validate --cv ... FILE1 FILE2 ...` parse OBO files once and reuse them across documents.
- CLI exit codes: `0` success, `1` findings at/above `--fail-on` (default: `error`) or `fmt --check` mismatch, `2` bad CLI args, `3` I/O or unwritable conversion error.
- Pre-`1.0` and unpublished on crates.io, PyPI, and CRAN; 15 of 24 official spec examples validate with 0 `error`-level findings (see `corpus.md`).

## Guides & API

- [Overview](https://zamboni-lab.github.io/mztab-m-rs/introduction.md): Interfaces, core model, and validation layers.
- [Install](https://zamboni-lab.github.io/mztab-m-rs/install.md): Source install for CLI, Rust crates, Python, R, WebAssembly, and offline OBO files.
- [Command-Line Guide](https://zamboni-lab.github.io/mztab-m-rs/quickstart.md): `validate` (single & batch), `fmt`, `convert`, `inspect`, JSON findings schema, and exit codes.
- [Rust Core (`mztab-m`)](https://zamboni-lab.github.io/mztab-m-rs/library.md): Whole-document, streaming, validation, JSON, and writer examples.
- [OBO Vocabularies (`mztab-m-obo`)](https://zamboni-lab.github.io/mztab-m-rs/library-obo.md): Zero-copy `Ontology<'a>` and reusable `OwnedOntology`.
- [Shared Adapter Crate (`mztab-m-api`)](https://zamboni-lab.github.io/mztab-m-rs/library-api.md): Internal text-in/text-out API, `Vocabularies`, and batch JSON output.
- [Python (`mztab_m`)](https://zamboni-lab.github.io/mztab-m-rs/python.md): PyO3 API, `Vocabularies` caching, return schemas, and source install.
- [R (`mztabm`)](https://zamboni-lab.github.io/mztab-m-rs/r.md): `extendr` functions, `vocabularies()` caching, data frame schema, and source install.
- [WebAssembly (`mztab-m-wasm`)](https://zamboni-lab.github.io/mztab-m-rs/wasm.md): `wasm-bindgen` exports, `Vocabularies`, build/test commands, and browser demo.
- [Bundled docs (`llms-full.txt`)](https://zamboni-lab.github.io/mztab-m-rs/llms-full.txt): Single-file concatenation of the guides, bindings, findings, design, and benchmarks.
- [Rust API Docs (rustdoc)](https://zamboni-lab.github.io/mztab-m-rs/api/mztab_m/index.html): Generated HTML API reference for all workspace crates.

## Reference

- [Findings Reference](https://zamboni-lab.github.io/mztab-m-rs/findings.md): Every `MZT-S*`, `MZT-T*`, and `MZT-X*` code, default severity, spec anchor, and jmzTab-m mapping.
- [Design](https://zamboni-lab.github.io/mztab-m-rs/design.md): Layering, workspace crates, internal DAG, JSON codec, error strategy, and verification.
- [Benchmarks](https://zamboni-lab.github.io/mztab-m-rs/benchmarks.md): Throughput, `dhat` heap profiling, JSON codec evolution, and WASM bundle size.

## Optional

- [Specification Example Corpus](https://zamboni-lab.github.io/mztab-m-rs/corpus.md): Per-file finding counts across the 21 pinned HUPO-PSI example files.
- [Specification Decisions](https://zamboni-lab.github.io/mztab-m-rs/decisions.md): 90+ recorded spec ambiguities and jmzTab-m deviations (`D-*`, `J-*`).
- [Contributing](https://zamboni-lab.github.io/mztab-m-rs/contributing.md): Local gates, commit rules, and AI-contribution expectations.
- [Security](https://zamboni-lab.github.io/mztab-m-rs/security.md): Threat model and private vulnerability reporting.
- [Changelog](https://zamboni-lab.github.io/mztab-m-rs/changelog.md): Unreleased changes and history.
- [Live Browser Demo](https://zamboni-lab.github.io/mztab-m-rs/demo/index.html): Client-side WebAssembly validator and converter.
"""


def load_link_processor():
    path = os.path.join(REPO_ROOT, "scripts", "mdbook-links.py")
    spec = importlib.util.spec_from_file_location("mdbook_links", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load {path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod.process_markdown


def parse_summary() -> list[tuple[str, str]]:
    chapters = []
    with open(SUMMARY_PATH, encoding="utf-8") as fh:
        for line in fh:
            m = SUMMARY_LINK_RE.match(line)
            if m:
                chapters.append((m.group(1), m.group(2)))
    return chapters


def slice_lines(text: str, start_s: str, end_s: str) -> str:
    lines = text.splitlines(keepends=True)
    start = int(start_s) - 1 if start_s else 0
    end = int(end_s) if end_s else len(lines)
    return "".join(lines[max(0, start) : end])


def resolve_includes(text: str, base_dir: str, seen: frozenset[str] = frozenset()) -> str:
    def repl(match: re.Match[str]) -> str:
        raw = match.group(1).strip()
        parts = raw.split(":")
        rel = parts[0]
        target = os.path.normpath(os.path.join(base_dir, rel))
        if target in seen:
            raise RuntimeError(f"cyclic #include: {target}")
        with open(target, encoding="utf-8") as fh:
            content = fh.read()
        if len(parts) == 2:
            content = slice_lines(content, parts[1], parts[1])
        elif len(parts) >= 3:
            content = slice_lines(content, parts[1], parts[2])
        return resolve_includes(content, os.path.dirname(target), seen | {target})

    return INCLUDE_RE.sub(repl, text)


def strip_presentation_html(text: str) -> str:
    def to_blockquote(match: re.Match[str]) -> str:
        inner = match.group(1).strip()
        quoted = "\n".join(f"> {line}" if line.strip() else ">" for line in inner.splitlines())
        return f"{quoted}\n\n"

    text = SITE_HERO_RE.sub("", text)
    text = SITE_ACTIONS_RE.sub("", text)
    text = CALLOUT_BLOCK_RE.sub(to_blockquote, text)
    text = re.sub(r"\n{3,}", "\n\n", text)
    return text.lstrip()


def main() -> int:
    if len(sys.argv) != 2:
        print(f"usage: {sys.argv[0]} <site-dir>", file=sys.stderr)
        return 2

    out_dir = sys.argv[1]
    os.makedirs(out_dir, exist_ok=True)
    process_markdown = load_link_processor()
    chapters = parse_summary()

    rendered: dict[str, str] = {}
    for _title, rel_path in chapters:
        src_path = os.path.join(SITE_SRC, rel_path)
        with open(src_path, encoding="utf-8") as fh:
            raw = fh.read()
        expanded = resolve_includes(raw, os.path.dirname(src_path), frozenset({src_path}))
        if "{{#include" in expanded:
            raise RuntimeError(f"unresolved #include in {rel_path}")
        cleaned = strip_presentation_html(expanded)
        linked = process_markdown(cleaned, rel_path).rstrip() + "\n"
        dest = os.path.join(out_dir, rel_path)
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        with open(dest, "w", encoding="utf-8") as fh:
            fh.write(linked)
        rendered[rel_path] = linked

    llms_path = os.path.join(out_dir, "llms.txt")
    with open(llms_path, "w", encoding="utf-8") as fh:
        fh.write(LLMS_TXT.lstrip())

    header = (
        "# mztab-m-rs — full documentation bundle\n\n"
        "Concatenated Markdown for the core guides, bindings, findings reference,\n"
        "design, and benchmarks. Large or secondary pages (`corpus.md`,\n"
        "`decisions.md`, `contributing.md`, `security.md`, `changelog.md`) are\n"
        f"linked individually from {SITE_BASE}llms.txt.\n"
    )
    sections = [header]
    for name in FULL_BUNDLE:
        sections.append(f"\n---\n\n<!-- source: {name} -->\n\n{rendered[name].rstrip()}\n")
    full_path = os.path.join(out_dir, "llms-full.txt")
    with open(full_path, "w", encoding="utf-8") as fh:
        fh.write("".join(sections))

    for rel in LLMS_URL_RE.findall(LLMS_TXT):
        expected = os.path.join(out_dir, rel)
        if not os.path.isfile(expected):
            raise RuntimeError(f"llms.txt points to missing file: {rel} ({expected})")

    print(
        f"generated {len(rendered)} markdown mirrors, llms.txt "
        f"({os.path.getsize(llms_path)} B), llms-full.txt ({os.path.getsize(full_path)} B)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
