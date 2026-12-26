"""Read, validate, convert and inspect mzTab-M metabolomics files.

A thin layer over the Rust `mztab-m` library: the same reader, validator
and writer as the `mztab-m` command, in process.

>>> import mztab_m
>>> findings = mztab_m.validate("MTD\\tmzTab-version\\t2.1\\n", layer="syntax")
>>> findings[0]["code"]
'MZT-S006'
"""

from typing import Optional, TypedDict, Union

from ._native import (
    SPEC_COMMIT,
    SPEC_VERSION,
    Vocabularies,
    __version__,
    canonical,
    codes,
    convert,
    format_param,
    inspect,
    parse,
    parse_param,
    read_file,
    validate,
    vocabulary_size,
    write,
    write_file,
)


class Finding(TypedDict):
    """A single validation diagnostic returned by :func:`validate`."""

    code: str
    severity: str
    layer: str
    line: Optional[int]
    column: Optional[int]
    cell: Optional[int]
    location: str
    summary: str
    detail: Optional[str]
    spec: str


class CodeInfo(TypedDict):
    """Catalog metadata for one diagnostic code returned by :func:`codes`."""

    code: str
    layer: str
    requirement: str
    summary: str
    spec: str


class InspectResult(TypedDict):
    """Document summary returned by :func:`inspect`."""

    version: Optional[str]
    id: Optional[str]
    title: Optional[str]
    profile: Optional[str]
    tables_profile: str
    ms_runs: int
    assays: int
    study_variables: int
    samples: int
    cvs: int
    sml_rows: Optional[int]
    smf_rows: Optional[int]
    sme_rows: Optional[int]
    reader_findings: int
    reader_errors: int


class ParamParts(TypedDict):
    """Parsed fields of a parameter returned by :func:`parse_param`."""

    cv_label: Optional[str]
    accession: Optional[str]
    name: str
    value: Optional[str]


class ParsedDocument(TypedDict):
    """Structured document returned by :func:`parse` and :func:`read_file`."""

    metadata: list[tuple[str, str]]
    sml: Optional[Union[dict[str, list[Optional[str]]], list[dict[str, Optional[str]]]]]
    smf: Optional[Union[dict[str, list[Optional[str]]], list[dict[str, Optional[str]]]]]
    sme: Optional[Union[dict[str, list[Optional[str]]], list[dict[str, Optional[str]]]]]
    comments: list[str]
    findings: list[Finding]


__all__ = [
    "SPEC_COMMIT",
    "SPEC_VERSION",
    "__version__",
    "CodeInfo",
    "Finding",
    "InspectResult",
    "ParamParts",
    "ParsedDocument",
    "Vocabularies",
    "canonical",
    "codes",
    "convert",
    "format_param",
    "inspect",
    "parse",
    "parse_param",
    "read_file",
    "validate",
    "vocabulary_size",
    "write",
    "write_file",
]
