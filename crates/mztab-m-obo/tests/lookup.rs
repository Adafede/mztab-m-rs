//! OBO parsing and the term lookup, alone and in semantic validation.

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use mztab_m::cv::{Term, TermLookup};
use mztab_m::validate::{self, Config};
use mztab_m::{Code, parse};
use mztab_m_obo::Ontology;

const MS: &str = "format-version: 1.2\r
data-version: 4.1.195\r
ontology: ms\r
\r
[Term]\r
id: MS:1000031\r
name: instrument model\r
def: \"An instrument model.\" [PSI:MS]\r
\r
[Term]\r
id: MS:1000483 ! a comment\r
name: Thermo Fisher Scientific instrument model\r
is_a: MS:1000031 ! instrument model\r
\r
[Term]\r
id: MS:1001911\r
name: Q Exactive\r
is_a: MS:1000483 {source=\"x\"} ! Thermo\r
relationship: has_units UO:0000221 ! dalton\r
\r
[Term]\r
id: MS:9000010\r
name: mass spectrometer component\r
\r
[Term]\r
id: MS:9000011\r
name: quadrupole rod\r
relationship: part_of MS:9000010 ! component\r
\r
[Term]\r
id: MS:1000001\r
name: sample number\r
is_obsolete: true\r
xref: value-type:xsd\\:string \"The allowed value-type for this CV term.\"\r
xref: PMID:12345\r
\r
[Term]\r
name: no id: dropped\r
\r
[Term]\r
id: MS:1000031\r
name: duplicate: first wins\r
\r
[Typedef]\r
id: part_of\r
name: part of\r
\r
[Term]\r
id: MS:9000001\r
name: loop a\r
is_a: MS:9000002\r
\r
[Term]\r
id: MS:9000002\r
name: loop b\r
is_a: MS:9000001\r
";

#[test]
fn parses_terms_and_header() {
    let ms = Ontology::parse(MS);
    assert_eq!(
        ms.len(),
        8,
        "four real terms, two synthetic part_of, one loop pair"
    );
    assert!(!ms.is_empty(), "not empty");
    assert_eq!(ms.data_version(), Some("4.1.195"), "header");
    assert_eq!(ms.version("MS"), Some("4.1.195"), "version of MS");
    assert_eq!(ms.version("UO"), None, "UO not covered");
    assert!(ms.covers("MS") && !ms.covers("UO"), "prefixes");
    assert_eq!(
        ms.term("MS:1000031"),
        Some(Term {
            name: "instrument model",
            obsolete: false,
            value_type: None,
            synonyms: &[],
        }),
        "first stanza wins"
    );
    assert_eq!(
        ms.term("MS:1000483").map(|t| t.name),
        Some("Thermo Fisher Scientific instrument model"),
        "comment stripped from id"
    );
    assert!(
        ms.term("MS:1000001").is_some_and(|t| t.obsolete),
        "obsolete"
    );
    assert_eq!(
        ms.term("MS:1000001").and_then(|t| t.value_type),
        Some("string"),
        "value type"
    );
    let plain = Ontology::parse(
        "[Term]\nid: X:1\nxref: value-type:xsd:int\nxref: value-type:other\nxref: value-type:xsd\\:\n",
    );
    assert_eq!(
        plain.term("X:1").and_then(|t| t.value_type),
        Some("int"),
        "unescaped form; others ignored"
    );
    let current = Ontology::parse(
        "[Term]\nid: MS:1000511\nname: ms level\nrelationship: has_value_type xsd:int ! The allowed value-type\nrelationship: has_units UO:1\n",
    );
    assert_eq!(
        current.term("MS:1000511").and_then(|t| t.value_type),
        Some("int"),
        "the current form, a relationship"
    );
    assert_eq!(ms.term("part_of"), None, "typedefs are not terms");
    assert!(Ontology::parse("").is_empty(), "empty text");
}

#[test]
fn ancestors_follow_is_a_and_part_of() {
    let ms = Ontology::parse(MS);
    assert!(ms.is_descendant("MS:1000483", "MS:1000031"), "is_a");
    assert!(
        ms.is_descendant("MS:1001911", "MS:1000031"),
        "transitive is_a"
    );
    assert!(ms.is_descendant("MS:9000011", "MS:9000010"), "part_of");
    assert!(
        !ms.is_descendant("MS:1001911", "UO:0000221"),
        "other relationships are not followed"
    );
    assert!(
        !ms.is_descendant("MS:1000031", "MS:1000031"),
        "strict descendants only"
    );
    assert!(!ms.is_descendant("MS:404", "MS:1000031"), "unknown term");
    assert!(
        !ms.is_descendant("MS:9000001", "MS:1000031"),
        "a cycle ends"
    );
    assert!(
        !ms.is_descendant("MS:9000001", "MS:9000001"),
        "strict descendants only, even in a cycle"
    );
}

#[test]
fn handles_bom_inline_comments_and_escaped_synonym_quotes() {
    let obo = "\u{FEFF}format-version: 1.2\n\
               data-version: 2026-01-01 ! release\n\
               ontology: ms ! comment\n\n\
               [Term]\n\
               id: MS:1\n\
               name: quoted\n\
               is_obsolete: true ! replaced\n\
               synonym: \"a \\\"b\\\" c\" EXACT []\n\
               synonym: \"not exact\" EXACTISH []\n";
    let parsed = Ontology::parse(obo);
    assert!(parsed.covers("MS"), "BOM stripped before header");
    assert_eq!(parsed.version("MS"), Some("2026-01-01"), "comment stripped");
    let t = parsed.term("MS:1").expect("term");
    assert!(t.obsolete, "inline comment stripped on is_obsolete");
    assert_eq!(
        t.synonyms,
        &[r#"a \"b\" c"#],
        "escaped quotes and scope boundary"
    );
}

#[test]
fn drives_semantic_validation() {
    let ms = Ontology::parse(MS);
    let uo = Ontology::parse("[Term]\nid: UO:0000010\nname: second\n");
    let input = "MTD\tmzTab-version\t2.1.0-M\n\
                 MTD\tinstrument[1]-name\t[MS, MS:1001911, Q Exactive, ]\n\
                 MTD\tinstrument[1]-source\t[MS, MS:1000001, sample number, ]\n\
                 MTD\tinstrument[1]-detector\t[MS, MS:1000483, wrong name, ]\n\
                 MTD\tcv[1]-label\tMS\n\
                 MTD\tcv[1]-version\t4.1.0\n\
                 MTD\tcolunit-small_molecule\tx=[UO, UO:0000010, second, ]\n";
    let model = parse(input).mztab;
    let lookups = [&ms, &uo];
    let findings = validate::semantic(&model, &Config::default(), &lookups);
    let codes: Vec<Code> = findings.iter().map(|f| f.code).collect();
    for code in [
        Code::ObsoleteTerm,
        Code::TermName,
        Code::CvRule,
        Code::CvVersion,
        Code::CvUndeclared,
    ] {
        assert!(codes.contains(&code), "{code} in {codes:?}");
    }
    assert!(
        !findings
            .iter()
            .any(|f| f.code == Code::CvRule && f.to_string().contains("MS:1001911")),
        "Q Exactive is an instrument model: {findings:?}"
    );
}

/// A file covers its own namespace (its `ontology:` header), not the
/// foreign terms it carries; `cover` widens it.
#[test]
fn coverage_follows_the_namespace() {
    let text = "format-version: 1.2\nontology: ms\n\n[Term]\nid: MS:1\nname: a\n\n[Term]\nid: UO:1\nname: b\n";
    let ms = Ontology::parse(text);
    assert!(ms.covers("MS"), "own namespace");
    assert!(!ms.covers("UO"), "carried, not covered");
    assert!(ms.term("UO:1").is_some(), "the carried term is still there");
    let widened = ms.cover("UO");
    assert!(widened.covers("UO"), "widened");
    let headerless = Ontology::parse("[Term]\nid: MS:1\n\n[Term]\nid: UO:1\n");
    assert!(
        headerless.covers("MS") && headerless.covers("UO"),
        "every prefix"
    );
    let subpath =
        Ontology::parse("ontology: stato/stato\n\n[Term]\nid: STATO:0000228\n[Term]\nid: OBI:1\n");
    assert!(
        subpath.covers("STATO") && !subpath.covers("OBI"),
        "ROBOT ontology path uses first segment"
    );
}

/// Exact synonyms are names of the term; other scopes and malformed lines
/// are not.
#[test]
fn exact_synonyms_are_names() {
    let text = "[Term]\nid: MS:1\nname: collision-induced dissociation\n\
                synonym: \"CID\" EXACT []\nsynonym: \"CAD\" RELATED []\n\
                synonym: no quotes EXACT\nsynonym: \"unclosed EXACT\n";
    let ms = Ontology::parse(text);
    assert_eq!(
        ms.term("MS:1").map(|t| t.synonyms.to_vec()),
        Some(vec!["CID"]),
        "only the exact one"
    );
    let input = "MTD\tmzTab-version\t2.1.0-M\nMTD\tinstrument[1]-name\t[MS, MS:1, cid, ]\n\
                 MTD\tinstrument[1]-source\t[MS, MS:1, CAD, ]\n";
    let model = parse(input).mztab;
    let lookups = [&ms];
    let names: Vec<String> = validate::semantic(&model, &Config::default(), &lookups)
        .iter()
        .filter(|f| f.code == Code::TermName)
        .map(|f| f.location.to_string())
        .collect();
    assert_eq!(names.len(), 1, "CAD is not exact: {names:?}");
}

#[test]
fn obo_comments_qualifiers_tabs_empty_targets_and_eq() {
    let obo = "[Term] ! inline stanza comment\n\
               id: MS:10 ! id comment\n\
               name: percent \\! \\{v\\} {alt=\"1\"} ! trailing comment\n\
               relationship: part_of\tMS:1 ! tab after part_of\n\
               relationship: has_value_type\txsd:int ! tab after has_value_type\n\
               \n\
               [Term]\n\
               id: MS:1\n\
               name: parent\n\
               is_a: ! empty\n";
    let parsed = Ontology::parse(obo);
    let term = parsed.term("MS:10").expect("MS:10 parsed with ! comment");
    assert_eq!(
        term.name, "percent \\! \\{v\\}",
        "name stops at unescaped comment/qualifiers, keeps escapes"
    );
    assert_eq!(term.value_type, Some("int"), "tab after has_value_type");
    assert!(
        parsed.is_descendant("MS:10", "MS:1"),
        "tab after part_of resolves parent"
    );
    assert!(
        !parsed.is_descendant("MS:1", ""),
        "empty is_a target never inserted"
    );

    // Header empty targets & observationally equal ontologies with/without namespace header.
    let empty_hdr = Ontology::parse(
        "data-version: ! empty\nontology: ! empty\n[Term]\nid: ! empty\n[Term]\nid: MS:1\n",
    );
    assert_eq!(empty_hdr.data_version(), None);
    assert!(empty_hdr.term("").is_none());
    let with_ns = Ontology::parse("ontology: ms\n[Term]\nid: MS:1\n");
    let without_ns = Ontology::parse("[Term]\nid: MS:1\n");
    assert_eq!(
        with_ns, without_ns,
        "observationally identical ontologies compare equal"
    );
}

#[test]
fn arena_eq_external_value_type_synonym_and_diamond_dfs() {
    let fwd = Ontology::parse(
        "[Term]\nid: MS:1\nname: root\n\
         [Term]\nid: MS:2\nname: left\nis_a: MS:1\n\
         [Term]\nid: MS:3\nname: right\nis_a: MS:1\n\
         [Term]\nid: MS:4\nname: leaf\nis_a: MS:2\nis_a: MS:3\n",
    );
    let rev = Ontology::parse(
        "[Term]\nid: MS:4\nname: leaf\nis_a: MS:2\nis_a: MS:3\n\
         [Term]\nid: MS:3\nname: right\nis_a: MS:1\n\
         [Term]\nid: MS:2\nname: left\nis_a: MS:1\n\
         [Term]\nid: MS:1\nname: root\n",
    );
    assert_eq!(fwd, rev, "sorted arena makes PartialEq order-independent");
    assert!(fwd.is_descendant("MS:4", "MS:1"), "diamond reaches root");
    assert!(!fwd.is_descendant("MS:4", "MS:999"), "diamond miss");

    let ext = Ontology::parse(
        "[Term]\nid: MS:1\nis_a: EXT:1\n\
         [Term]\nid: MS:2\nis_a: MS:1\n\
         [Term]\nid: MS:3\nname: orphan\n",
    );
    assert!(ext.is_descendant("MS:1", "EXT:1"), "1-hop external parent");
    assert!(!ext.is_descendant("MS:1", "EXT:2"), "missing external");
    assert!(ext.is_descendant("MS:2", "EXT:1"), "transitive external");
    assert!(!ext.is_descendant("MS:3", "EXT:1"), "no parents");

    let edge = Ontology::parse(
        "[Term]\nid: X:1\nxref: value-type:xsd\\:float!comment\nsynonym: \"\" EXACT []\n\
         [Term]\nid: X:2\nxref: value-type:xsd:double\t\"doc\"\n\
         [Term]\nid: X:3\nxref: value-type:xsd:int!inline\n",
    );
    assert_eq!(edge.term("X:1").and_then(|t| t.value_type), Some("float"));
    assert_eq!(
        edge.term("X:1").map(|t| t.synonyms),
        Some(&[][..]),
        "empty EXACT synonym rejected"
    );
    assert_eq!(edge.term("X:2").and_then(|t| t.value_type), Some("double"));
    assert_eq!(edge.term("X:3").and_then(|t| t.value_type), Some("int"));

    let cyc = Ontology::parse(
        "[Term]\nid: C:1\nis_a: C:2\n\
         [Term]\nid: C:2\nis_a: C:1\nis_a: C:3\n\
         [Term]\nid: C:3\n",
    );
    assert!(cyc.is_descendant("C:1", "C:2"));
    assert!(cyc.is_descendant("C:2", "C:1"));
    assert!(cyc.is_descendant("C:1", "C:3"));
    assert!(!cyc.is_descendant("C:1", "C:4"));
}

#[test]
fn owned_ontology_matches_borrowed_behavior() {
    use mztab_m_obo::OwnedOntology;

    let text = "ontology: ms\ndata-version: releases/4.2.17\n\n\
                [Term]\nid: MS:1\nname: root\n\
                [Term]\nid: MS:2\nname: left\nis_a: MS:1\nsynonym: \"L-syn\" EXACT []\n\
                [Term]\nid: MS:3\nname: right\nis_a: MS:1\nxref: value-type:xsd\\:int\n\
                [Term]\nid: MS:4\nname: leaf\nis_a: MS:2\nis_a: MS:3\nis_a: EXT:1\nis_obsolete: true\n";
    let borrowed = Ontology::parse(text);
    let owned = OwnedOntology::parse(text);
    assert_eq!(owned, borrowed.to_owned_ontology());
    assert_eq!(owned.len(), 4);
    assert!(!owned.is_empty());
    assert_eq!(owned.data_version(), Some("releases/4.2.17"));
    assert!(owned.covers("MS"));
    assert!(!owned.covers("EXT"));
    assert_eq!(owned.version("MS"), Some("releases/4.2.17"));
    assert_eq!(owned.version("EXT"), None);
    let covered = owned.cover("EXT");
    assert!(covered.covers("EXT"));
    assert!(covered.term("MS:4").is_some_and(|t| t.obsolete));
    assert_eq!(covered.term("MS:3").and_then(|t| t.value_type), Some("int"));
    assert!(covered.has_synonym("MS:2", "l-syn"));
    assert!(!covered.has_synonym("MS:2", "nope"));
    assert!(!covered.has_synonym("MS:999", "l-syn"));
    assert!(covered.is_descendant("MS:4", "MS:1"));
    assert!(covered.is_descendant("MS:4", "EXT:1"));
    assert!(!covered.is_descendant("MS:4", "MS:4"));
    assert!(!covered.is_descendant("MS:999", "MS:1"));

    let rev = OwnedOntology::parse(
        "ontology: ms\ndata-version: releases/4.2.17\n\n\
         [Term]\nid: MS:4\nname: leaf\nis_a: MS:2\nis_a: MS:3\nis_a: EXT:1\nis_obsolete: true\n\
         [Term]\nid: MS:3\nname: right\nis_a: MS:1\nxref: value-type:xsd\\:int\n\
         [Term]\nid: MS:2\nname: left\nis_a: MS:1\nsynonym: \"L-syn\" EXACT []\n\
         [Term]\nid: MS:1\nname: root\n",
    );
    assert_eq!(OwnedOntology::parse(text), rev);
    assert_eq!(
        OwnedOntology::parse(text).cover("A").cover("B"),
        OwnedOntology::parse(text).cover("B").cover("A")
    );
    assert_eq!(covered.clone().cover("MS"), covered);
    assert!(OwnedOntology::default().is_empty());

    let mixed_obo = "[Term]\nid: MS:1\nis_a: EXT:1\n\
                     [Term]\nid: MS:2\nis_a: EXT:2\nis_a: MS:1\n\
                     [Term]\nid: MS:3\nis_a: MS:2\n";
    let mixed_b = Ontology::parse(mixed_obo);
    let mixed_o = OwnedOntology::parse(mixed_obo);
    assert!(mixed_b.is_descendant("MS:3", "EXT:1"));
    assert!(mixed_o.is_descendant("MS:3", "EXT:1"));
    assert!(mixed_b.is_descendant("MS:3", "EXT:2"));
    assert!(mixed_o.is_descendant("MS:3", "EXT:2"));
    assert!(!mixed_b.is_descendant("MS:3", "EXT:3"));
    assert!(!mixed_o.is_descendant("MS:3", "EXT:3"));
    assert!(mixed_b.is_descendant("MS:2", "EXT:1"));
    assert!(mixed_o.is_descendant("MS:2", "EXT:1"));
    assert!(!mixed_o.is_descendant("MS:1", "EXT:3"));
}

/// PSI-MS gives some terms several value types (`MS:1003276`: string,
/// integer and float), any of which a value may have.
#[test]
fn owned_ontologies_differ_when_any_part_differs() {
    use mztab_m_obo::OwnedOntology;

    let base = "ontology: ms\ndata-version: 1\n\n\
                [Term]\nid: MS:1\nname: root\n\
                [Term]\nid: MS:2\nname: leaf\nis_a: MS:1\nsynonym: \"l\" EXACT []\n\
                xref: value-type:xsd\\:int\n";
    let parsed = OwnedOntology::parse(base);
    assert_eq!(parsed, OwnedOntology::parse(base));
    for (what, from, to) in [
        ("version", "data-version: 1", "data-version: 2"),
        ("namespace", "ontology: ms", "ontology: uo"),
        ("term count", "[Term]\nid: MS:1\nname: root\n", ""),
        ("accession", "id: MS:1\n", "id: MS:0\n"),
        ("name", "name: leaf", "name: twig"),
        (
            "obsolete",
            "name: leaf\n",
            "name: leaf\nis_obsolete: true\n",
        ),
        ("value type", "xsd\\:int", "xsd\\:float"),
        ("synonym", "\"l\" EXACT", "\"m\" EXACT"),
        ("parent", "is_a: MS:1", "is_a: MS:9"),
    ] {
        assert!(base.contains(from), "{what}");
        let other = OwnedOntology::parse(&base.replacen(from, to, 1));
        assert!(parsed != other, "{what}");
    }
}

#[test]
fn term_with_several_value_types_has_none_to_check() {
    let obo = Ontology::parse(
        "[Term]\nid: MS:1003276\nname: other attribute value\n\
         relationship: has_value_type xsd:string ! The allowed value-type for this CV term\n\
         relationship: has_value_type xsd:integer ! The allowed value-type for this CV term\n\
         relationship: has_value_type xsd:float ! The allowed value-type for this CV term\n\
         [Term]\nid: MS:1000511\nname: ms level\n\
         xref: value-type:xsd\\:int \"The allowed value-type for this CV term.\"\n\
         relationship: has_value_type xsd:int ! The allowed value-type for this CV term\n\
         [Term]\nid: MS:1009999\nname: conflicting then repeated\n\
         relationship: has_value_type xsd:int\n\
         relationship: has_value_type xsd:float\n\
         relationship: has_value_type xsd:int\n",
    );
    assert_eq!(obo.term("MS:1003276").and_then(|t| t.value_type), None);
    assert_eq!(
        obo.term("MS:1000511").and_then(|t| t.value_type),
        Some("int")
    );
    assert_eq!(obo.term("MS:1009999").and_then(|t| t.value_type), None);
}
