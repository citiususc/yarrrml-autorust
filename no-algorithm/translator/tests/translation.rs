use std::{fs, path::PathBuf, process::Command};

use oxttl::TurtleParser;
use yarrrml_translator::translate;

fn valid(input: &str) -> String {
    let translation = translate(input).unwrap();
    assert!(
        translation.warnings.is_empty(),
        "{:?}",
        translation.warnings
    );
    assert_turtle(&translation.turtle);
    translation.turtle
}

fn assert_turtle(turtle: &str) {
    for triple in TurtleParser::new()
        .with_base_iri("https://test.invalid/mapping.ttl")
        .unwrap()
        .for_slice(turtle)
    {
        triple.unwrap();
    }
}

fn includes(turtle: &str, values: &[&str]) {
    for value in values {
        assert!(turtle.contains(value), "missing {value:?} in:\n{turtle}");
    }
}

#[test]
fn lexical_forms_and_static_datatypes() {
    let turtle = valid(
        r#"
prefixes: {ex: 'urn:test:'}
m:
  data:
    s: ex:item
    po:
      - [ex:integer, +002]
      - [ex:decimal, 1.50, xsd:decimal]
      - [ex:exponent, 1e3]
      - [ex:float, 1.]
      - [ex:hex, 0xA]
      - [ex:infinite, -.Inf]
      - [ex:nan, .NAN]
      - [ex:boolean, True]
      - [ex:string, 'True']
      - [ex:localized, {v: '¡Hola!', datatype: rdf:langString, language: es-MX}]
"#,
    );
    includes(
        &turtle,
        &[
            r#"rml:constant "+002"^^xsd:integer"#,
            r#"rml:constant "1.50"^^<http://www.w3.org/2001/XMLSchema#decimal>"#,
            r#"rml:constant "1e3"^^xsd:double"#,
            r#"rml:constant "1."^^xsd:double"#,
            r#"rml:constant "0xA"^^xsd:integer"#,
            r#"rml:constant "-INF"^^xsd:double"#,
            r#"rml:constant "NaN"^^xsd:double"#,
            r#"rml:constant "true"^^xsd:boolean"#,
            r#"rml:constant "True""#,
            r#"rml:constant "¡Hola!"@es-MX"#,
        ],
    );
}

#[test]
fn rule_identifiers_and_mapped_iris_have_independent_bases() {
    let turtle = valid(
        r#"
ruleBase: https://rules.invalid/mapping?version=2#previous
base: https://data.invalid/root/
prefixes: {part: 'local/'}
mappings:
  'Montréal / #':
    base: https://override.invalid/
    s: part:../subject
    po:
      - [a, 'urn:kind:record']
      - ['https://data.invalid/p', {v: 'http://example.test/~alice'}]
"#,
    );
    includes(
        &turtle,
        &[
            "<https://rules.invalid/mapping?version=2#Montréal%20%2F%20%23>",
            "rml:baseIRI <https://override.invalid/>",
            "rml:constant <https://override.invalid/local/../subject>",
            "rml:constant <urn:kind:record>",
            "rml:constant \"http://example.test/~alice\"",
        ],
    );
}

#[test]
fn escaped_template_references_and_dynamic_metadata() {
    let turtle = valid(
        r#"
prefixes: {p: 'urn:predicate:'}
mappings:
  records:
    sources: data.csv~csv
    s: 'https://data.invalid/$(id)~unsafeiri'
    po:
      - [p:source, 'raw\:$(p:column) {$(a\(b\)\\c)}']
      - [p:fixed, {value: '{preserved}', datatype: '$(datatype)'}]
      - [p:tagged, {value: '', language: '$(language)'}]
      - [p:reference, '$(p:column)']
"#,
    );
    includes(
        &turtle,
        &[
            r#"rml:termType rml:UnsafeIRI"#,
            r#"rml:reference "p:column""#,
            r#"rml:template "raw:{p:column} \\{{a(b)\\\\c}\\}""#,
            r#"rml:template "\\{preserved\\}""#,
            r#"rml:datatypeMap [ rml:reference "datatype" ]"#,
            "<http://w3id.org/rml/fn/IF>",
            r#"rml:languageMap [ rml:reference "language" ]"#,
        ],
    );
}

#[test]
fn sources_targets_functions_nested_collections_and_joins() {
    let turtle = valid(
        r#"
prefixes: {ex: 'urn:catalog:'}
sources:
  inventory:
    access: [first.csv, second.csv]
    delimiter: ';'
    root: cwd
    nullValues: ['', 'NULL']
targets:
  export: [export.trig.gz, trig, gzip]
m:
  item:
    sources: inventory
    s:
      - {v: 'urn:item:$(id)', t: export}
      - 'urn:product:$(id)'
    c: [$(active), 'yes']
    g: [defaultGraph, 'urn:catalog:data']
    po:
      - p: ex:members
        o:
          list:
            - mapping: member
              c: [$(memberID), $(id)]
            - bag:
                - f: [select, portion]
                  pms:
                    - pm: sample
                      v: {f: nested, pms: [[input, $(id)]]}
          empty: true
          strategy: cartesianProduct
  member:
    source: members.csv~csv
    s: urn:member:$(id)
"#,
    );
    includes(
        &turtle,
        &[
            "<#inventory_0>",
            "<#inventory_1>",
            "<#item_0>",
            "<#item_3>",
            "csvw:delimiter \";\"",
            "rml:null \"NULL\"",
            "rml:serialization formats:TriG",
            "rml:compression rml:gzip",
            "rml:logicalTarget <#export>",
            "http://w3id.org/rml/defaultGraph",
            "rml:gatherAs rdf:List",
            "rml:gatherAs rdf:Bag",
            "rml:strategy rml:cartesianProduct",
            "rml:allowEmptyListAndContainer true",
            "rml:parentTriplesMap <#member>",
            "http://w3id.org/rml/fn/equals",
            "http://w3id.org/rml/fn/nested",
            "http://w3id.org/rml/fn/portion",
        ],
    );
    assert!(!turtle.contains("rml:CurrentWorkingDirectory"));
}

#[test]
fn logical_views_use_joined_field_scope_and_annotations() {
    let turtle = valid(
        r#"
sources:
  child:
    viewOn: child.csv
    fields: {kid: $(id)}
    innerJoin:
      - parent: parent
        c: [$(kid), $(pid)]
        fields: {name: $(label)}
    annotations:
      - inclusion: kid
        targetView: parent
        targetFields: pid
  parent:
    viewOn: [parent.csv]
    fields: {pid: $(id), label: $(name)}
m:
  result:
    source: child
    s: 'urn:output:$(kid)'
    po: [['urn:output:name', $(name)]]
"#,
    );
    includes(
        &turtle,
        &[
            "rml:logicalSource <#child>",
            "rml:innerJoin",
            "rml:parentLogicalView <#parent>",
            "rml:InclusionDependencyAnnotation",
            r#"rml:onFields ( "kid" )"#,
            r#"rml:targetFields ( "pid" )"#,
            r#"rml:childMap [ rml:reference "kid" ]"#,
            r#"rml:parentMap [ rml:reference "pid" ]"#,
        ],
    );
}

#[test]
fn inverse_rules_use_swapped_joins_and_all_source_subject_pairs() {
    let turtle = valid(
        r#"
m:
  record:
    sources: [one.csv~csv, two.csv~csv]
    s: ['urn:data:$(id)', 'urn:alt:$(id)']
    g: urn:graph:fixed
    po:
      - i: urn:predicate:inverse
        o: {value: 'urn:child:$(child)', type: iri}
      - p: urn:predicate:forward
        i: urn:predicate:back
        o: {mapping: other, c: [$(foreign), $(id)]}
  other:
    sources: other.csv~csv
    s: ['urn:other:$(id)', 'urn:secondary:$(id)']
"#,
    );
    includes(
        &turtle,
        &[
            "<#record_inverse_0_0>",
            "<#record_inverse_0_1>",
            "<#record_inverse_1_0>",
            "<#record_inverse_1_1>",
            "rml:parentTriplesMap <#record_3>",
            r#"rml:childMap [ rml:reference "id" ]"#,
            r#"rml:parentMap [ rml:reference "foreign" ]"#,
        ],
    );
    assert!(!turtle.contains("<#record_inverse_0_2>"));
}

#[test]
fn valid_documents_warn_for_probable_mistakes() {
    let translation = translate(
        r#"
sources:
  sheet: {access: data.csv, nullValues: [NULL, 'NULL']}
m:
  subject:
    s: 'urn:row:$(id)'
    misspelling: ignored
"#,
    )
    .unwrap();
    assert_turtle(&translation.turtle);
    assert_eq!(translation.warnings.len(), 3);
    assert!(
        translation
            .warnings
            .iter()
            .any(|message| message.contains("without a source"))
    );
    assert!(
        translation
            .warnings
            .iter()
            .any(|message| message.contains("YAML null"))
    );
    assert!(
        translation
            .warnings
            .iter()
            .any(|message| message.contains("unknown key"))
    );
    assert!(translate("mappings: {}").unwrap().warnings[0].contains("no mappings"));
}

#[test]
fn malformed_documents_are_rejected_with_specific_diagnostics() {
    let cases = [
        ("non-mapping root", "[broken]", "expected a mapping"),
        (
            "multiple YAML documents",
            "m: {}\n---\nm: {}",
            "one YAML document",
        ),
        ("duplicate keys", "m: {}\nm: {}", "duplicate YAML key"),
        (
            "conflicting key forms",
            "m: {}\nmappings: {}",
            "multiple forms",
        ),
        ("empty rule", "m: {test: {}}", "no content"),
        ("relative base", "base: relative", "absolute IRI"),
        (
            "empty prefix",
            "prefixes: {'': 'urn:no:'}",
            "invalid prefix",
        ),
        (
            "unknown source",
            "m: {test: {sources: unknown}}",
            "undefined source",
        ),
        (
            "unknown target",
            "m: {test: {s: {v: 'urn:x:', targets: missing}}}",
            "undefined target",
        ),
        (
            "bad compression",
            "targets: {t: [a.ttl, turtle, rar]}",
            "unknown compression",
        ),
        (
            "bad reference",
            "m: {test: {s: 'urn:bad:$(incomplete'}}",
            "unterminated reference",
        ),
        (
            "bad blank constant",
            "m: {test: {s: abc~blank}}",
            "blank node cannot have a constant",
        ),
        (
            "bad source defaults",
            "sources: {input: {access: [a.csv, b.json], iterator: '$'}}",
            "different reference formulations",
        ),
        (
            "missing iterator",
            "sources: {input: data.json}",
            "requires an iterator",
        ),
        (
            "invalid namespace context",
            "sources: {input: {access: a.csv, namespaces: {x: 'urn:x:'}}}",
            "namespaces require",
        ),
        (
            "missing parent mapping",
            "m: {item: {po: [[a, {mapping: other}]]}}",
            "undefined mapping",
        ),
        (
            "bad join pair",
            "m: {a1: {po: [[a, {mapping: a2, c: [a, b, c]}]]}, a2: {s: 'urn:one:'}}",
            "join condition must be",
        ),
        (
            "invalid inverse object",
            "m: {r: {s: 'urn:s:', po: [{p: 'urn:p:', i: 'urn:i:', o: string}]}}",
            "requires an IRI or blank-node object",
        ),
        (
            "view cycle",
            "sources: {v: {viewOn: v, fields: {x: '$(x)'}}}",
            "cyclic viewOn",
        ),
        (
            "bad field name",
            "sources: {v: {viewOn: [x.csv], fields: {x_y: '$(x)'}}}",
            "must be alphanumeric",
        ),
        (
            "unknown field",
            "sources: {v: {viewOn: [x.csv], fields: {x: '$(x)'}}}\nm: {r: {sources: v, s: 'urn:row:$(missing)'}}",
            "undefined view field",
        ),
        (
            "ambiguous annotation",
            "sources: {v: {viewOn: [x.csv], fields: {x: '$(x)'}, annotations: [{unique: x, notNull: x}]}}",
            "exactly one annotation key",
        ),
        (
            "rule name collision",
            "sources: {r: x.csv}\nm: {r: {s: 'urn:r:'}}",
            "duplicate generated rule name",
        ),
        (
            "bad term type",
            "m: {r: {s: 'urn:r:~thing'}}",
            "unknown term type",
        ),
    ];
    for (name, input, diagnostic) in cases {
        match translate(input) {
            Ok(_) => panic!("{name} unexpectedly succeeded"),
            Err(error) => assert!(error.contains(diagnostic), "{name}: {error}"),
        }
    }
}

#[test]
fn cli_errors_keep_stdout_empty() {
    let binary = env!("CARGO_BIN_EXE_yarrrml-translator");
    let mut path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    path.push("invalid-mapping.yml");
    fs::write(&path, "mappings: {broken: {sources: missing}}").unwrap();
    let invalid = Command::new(binary).arg(&path).output().unwrap();
    assert!(!invalid.status.success());
    assert!(invalid.stdout.is_empty());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("undefined source"));
    fs::remove_file(&path).unwrap();
    let missing = Command::new(binary).arg(&path).output().unwrap();
    assert!(!missing.status.success());
    assert!(missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("cannot read"));
    for args in [vec![], vec!["a.yml", "b.yml"]] {
        let output = Command::new(binary).args(args).output().unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("usage"));
    }
}

#[test]
fn web_sources_are_numbered_in_document_order() {
    let turtle = valid(
        r#"
mappings:
  record:
    source:
      type: wot
      access: https://api.invalid/first
      referenceFormulation: jsonpath
      iterator: '$'
    s: 'urn:row:$(id)'
sources:
  second:
    type: wot
    access: https://api.invalid/second
    referenceFormulation: jsonpath
    iterator: '$'
  view:
    viewOn:
      type: wot
      access: https://api.invalid/third
      referenceFormulation: jsonpath
      iterator: '$'
    fields: {id: $(id)}
"#,
    );
    includes(
        &turtle,
        &[
            r#"<#propertyAffordance_0> a td:PropertyAffordance ; td:hasForm [ a td:Form ; hctl:hasTarget "https://api.invalid/first""#,
            r#"<#propertyAffordance_1> a td:PropertyAffordance ; td:hasForm [ a td:Form ; hctl:hasTarget "https://api.invalid/second""#,
            r#"<#propertyAffordance_2> a td:PropertyAffordance ; td:hasForm [ a td:Form ; hctl:hasTarget "https://api.invalid/third""#,
        ],
    );
}
