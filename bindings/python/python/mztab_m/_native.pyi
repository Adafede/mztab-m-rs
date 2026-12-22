from typing import Mapping, Optional, Sequence, TypedDict, Union

SPEC_COMMIT: str
SPEC_VERSION: str
__version__: str

class Finding(TypedDict):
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
    code: str
    layer: str
    requirement: str
    summary: str
    spec: str

class InspectResult(TypedDict):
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

Text = Union[str, bytes, bytearray]

class Vocabularies:
    def __init__(self, vocabularies: Sequence[str]) -> None: ...
    def __len__(self) -> int: ...
    @property
    def term_count(self) -> int: ...
    def validate(
        self,
        text: Text,
        *,
        layer: str = "semantic",
        severities: Optional[Mapping[str, str]] = None,
        format: Optional[str] = None,
    ) -> list[Finding]: ...

def validate(
    text: Text,
    *,
    vocabularies: Optional[Union[Vocabularies, Sequence[str]]] = None,
    layer: str = "semantic",
    severities: Optional[Mapping[str, str]] = None,
    format: Optional[str] = None,
) -> list[Finding]: ...
def convert(text: Text, to: str, *, lossy: bool = False, format: Optional[str] = None) -> str: ...
def canonical(text: Text, *, format: Optional[str] = None) -> str: ...
def inspect(text: Text, *, format: Optional[str] = None) -> InspectResult: ...
class ParamParts(TypedDict):
    cv_label: Optional[str]
    accession: Optional[str]
    name: str
    value: Optional[str]

class ParsedDocument(TypedDict):
    metadata: list[tuple[str, str]]
    sml: Optional[Union[dict[str, list[Optional[str]]], list[dict[str, Optional[str]]]]]
    smf: Optional[Union[dict[str, list[Optional[str]]], list[dict[str, Optional[str]]]]]
    sme: Optional[Union[dict[str, list[Optional[str]]], list[dict[str, Optional[str]]]]]
    comments: list[str]
    findings: list[Finding]

def parse(
    text: Text,
    *,
    format: Optional[str] = None,
    validate: bool = True,
    orient: str = "columns",
) -> ParsedDocument: ...
def read_file(
    path: str,
    *,
    format: Optional[str] = None,
    validate: bool = True,
    orient: str = "columns",
) -> ParsedDocument: ...
def write(
    metadata: Sequence[tuple[str, str]],
    *,
    sml: Optional[Mapping[str, Sequence[object]]] = None,
    smf: Optional[Mapping[str, Sequence[object]]] = None,
    sme: Optional[Mapping[str, Sequence[object]]] = None,
    comments: Optional[Sequence[str]] = None,
    trailing_comments: Optional[Sequence[str]] = None,
    format: str = "tsv",
    base: Optional[Text] = None,
) -> str: ...
def write_file(
    path: str,
    metadata: Sequence[tuple[str, str]],
    *,
    sml: Optional[Mapping[str, Sequence[object]]] = None,
    smf: Optional[Mapping[str, Sequence[object]]] = None,
    sme: Optional[Mapping[str, Sequence[object]]] = None,
    comments: Optional[Sequence[str]] = None,
    trailing_comments: Optional[Sequence[str]] = None,
    format: str = "tsv",
    base: Optional[Text] = None,
) -> None: ...
def parse_param(text: str) -> ParamParts: ...
def format_param(
    name: str,
    *,
    cv_label: Optional[str] = None,
    accession: Optional[str] = None,
    value: Optional[str] = None,
) -> str: ...
def codes() -> list[CodeInfo]: ...
def vocabulary_size(text: str) -> int: ...
