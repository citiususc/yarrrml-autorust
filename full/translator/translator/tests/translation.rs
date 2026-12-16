mod support;

use std::process::Command;
use yarrrml_translator::translate;

fn success(input: &str) -> String {
    let (graph, warnings) = translate(input).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    support::parse(&graph).unwrap();
    graph
}

fn assert_literal(graph: &oxrdf::Graph, value: &str, datatype: oxrdf::NamedNodeRef<'_>) {
    let literal = oxrdf::LiteralRef::new_typed_literal(value, datatype);
    assert!(
        graph.triples_for_object(literal).next().is_some(),
        "missing {literal}"
    );
}

#[test]
fn separate_rule_base_and_mapping_bases() {
    let input = r#"
ruleBase: https://example.test/rules#previous
base: https://example.test/global/
prefixes:
  p: sub/
m:
  "two maps?#":
    base: https://example.test/local/
    source: [a.csv~csv, b.csv~csv]
    s: [p:../entry, urn:test:subject]
    po:
      - [p:property, 'prefix\:$(contact:label){end}']
"#;
    let graph = success(input);
    for id in 0..4 {
        assert!(graph.contains(&format!(
            "<https://example.test/rules#two%20maps%3F%23_{id}>"
        )));
    }
    assert!(graph.contains("<https://example.test/local/sub/../entry>"));
    assert!(graph.contains("<https://example.test/local/sub/property>"));
    assert!(graph.contains(r#""prefix:{contact:label}\\{end\\}""#));
}

#[test]
fn functions_conditions_and_ordered_collections() {
    let input = r#"
prefixes:
  ex: https://example.test/
sources:
  rows:
    access: [first.csv, second.csv]
mappings:
  record:
    sources: rows
    subjects: ex:record/$(id)
    condition: [$(active), 'yes']
    po:
      - predicates: ex:values
        objects:
          gather:
            - function: [lookup, result]
              parameters:
                - pm: input
                  v:
                    fn: inner
                    pms: [[data, $(entry)]]
            - - 1.50
              - xsd:decimal
          gatherAs: seq
          empty: true
          strategy: cartesianProduct
"#;
    let graph = success(input);
    for fragment in [
        "<#rows_0>",
        "<#rows_1>",
        "<#record_0>",
        "<#record_1>",
        "<http://w3id.org/rml/fn/equals>",
        "<http://w3id.org/rml/fn/result>",
        "<http://w3id.org/rml/fn/inner>",
        "<http://w3id.org/rml/cartesianProduct>",
        "<http://www.w3.org/1999/02/22-rdf-syntax-ns#Seq>",
    ] {
        assert!(graph.contains(fragment), "missing {fragment}");
    }
    let graph = support::parse(&graph).unwrap();
    assert_literal(&graph, "1.50", oxrdf::vocab::xsd::DECIMAL);
}

#[test]
fn inverse_reference_uses_parent_sources_and_swaps_join_expressions() {
    let graph = success(
        r#"
prefixes: {ex: 'https://example.test/'}
sources:
  children: data.csv
  parent:
    access: [parent.csv]
m:
  child:
    source: children
    s: ex:child/$(id)
    po:
      - i: ex:isParentOf
        p: ex:hasParent
        o:
          mapping: parent
          c: [$(parent), $(id)]
  parent:
    source: parent
    s: ex:parent/$(id)
"#,
    );
    let expected = support::parse(&graph).unwrap();
    let mut renamed = graph.replace("_:b", "_:new");
    assert!(support::isomorphic(
        expected.clone(),
        support::parse(&renamed).unwrap()
    ));
    assert!(graph.contains("<#child_inverse_0>"));
    assert!(graph.contains("<#parent_0>"));
    assert!(graph.contains("<http://w3id.org/rml/parentTriplesMap> <#child>"));
    renamed = renamed.replace("<#child_inverse_0>", "<#incorrect>");
    assert!(!support::isomorphic(
        expected.clone(),
        support::parse(&renamed).unwrap()
    ));
}

#[test]
fn views_annotations_graphs_and_target_shortcuts() {
    let graph = success(
        r#"
sources:
  records: &records [records.json~jsonpath, "$[*]"]
  view:
    viewOn: *records
    fields:
      id: $($.id)
      nested:
        iterator: $.parts[*]
        fields: {name: $($.name)}
    annotations: [{primaryKey: id}]
targets:
  result: [reports/result.trig, trig]
mappings:
  entry:
    source: view
    s:
      value: urn:entry:$(id)
      target: result
    graphs: [defaultGraph, $(id)~blank]
    po:
      - [urn:entry:name, $(nested.name), en~lang]
"#,
    );
    for expected in [
        "<http://w3id.org/rml/PrimaryKeyAnnotation>",
        "<http://w3id.org/rml/defaultGraph>",
        "<http://w3id.org/rml/BlankNode>",
        "<http://www.w3.org/ns/formats/TriG>",
        "<http://w3id.org/rml/logicalTarget> <#result>",
        "\"nested.name\"",
    ] {
        assert!(graph.contains(expected), "missing {expected}");
    }
}

#[test]
fn block_scalar_and_datatyped_constants_preserve_lexical_text() {
    let graph = success(
        r#"
sources:
  db:
    type: postgresql
    access: jdbc:postgresql://db.example/test
    iterator: >-
      SELECT id,
      name

      FROM customer
m:
  person:
    source: db
    s: urn:id:$(id)
    po:
      - [urn:bool, TRUE]
      - [urn:number, 1e3]
      - [urn:number, {value: 1.50, datatype: xsd:decimal}]
      - [urn:label, Alice, en~lang]
"#,
    );
    use oxrdf::vocab::xsd;
    let graph = support::parse(&graph).unwrap();
    assert_literal(&graph, "SELECT id, name\nFROM customer", xsd::STRING);
    assert_literal(&graph, "true", xsd::BOOLEAN);
    assert_literal(&graph, "1e3", xsd::DOUBLE);
    assert_literal(&graph, "1.50", xsd::DECIMAL);
    let label = oxrdf::Literal::new_language_tagged_literal("Alice", "en").unwrap();
    assert!(graph.triples_for_object(label.as_ref()).next().is_some());
}

#[test]
fn missing_references_and_unknown_keys_warn() {
    let (graph, warnings) =
        translate("m:\n  person:\n    subject: urn:old\n    s: urn:new:$(x)\n    unknown: ignored")
            .unwrap();
    assert!(graph.contains("urn:new:{x}"));
    assert!(!graph.contains("urn:old"));
    assert!(warnings.iter().any(|w| w.contains("last value used")));
    assert!(warnings.iter().any(|w| w.contains("unknown key")));
    assert!(warnings.iter().any(|w| w.contains("without a source")));
}

const INVALID: &[(&str, &str)] = &[
    ("m: {}\nm: {}", "duplicate YAML key"),
    ("base: relative/", "absolute IRI"),
    ("ruleBase: ./rules/", "absolute IRI"),
    ("prefixes: {'': 'urn:a:'}", "invalid prefix"),
    ("m: {x: {}}", "no content"),
    ("m: {x: {source: absent}}", "undefined source"),
    ("m: {x: {s: {v: 'urn:x', t: absent}}}", "undefined target"),
    (
        "m: {x: {po: [[p, {mapping: missing}]]}}",
        "undefined mapping",
    ),
    (
        "m: {x: {s: abc~blank}}",
        "blank node cannot have a constant",
    ),
    (
        "m: {x: {s: 'urn:x:$(unfinished'}}",
        "unfinished data reference",
    ),
    ("m: {x: {s: 'urn:x:$(one(two))'}}", "unescaped '('"),
    (
        "m: {x: {s: ['urn:a', 'urn:b']}, x_0: {s: 'urn:c'}}",
        "duplicate rule name",
    ),
    (
        "m: {x: {source: {access: [a.csv, b.xml]}}}",
        "different reference formulations",
    ),
    (
        "m: {x: {source: '*.unknown~csv', s: 'urn:x', po: [{i: 'urn:p', o: literal}]}}",
        "non-literal object",
    ),
    (
        "sources: {x: {access: a.csv, namespaces: {x: 'urn:x:'}}}",
        "require the xpath",
    ),
    (
        "sources: {x: {access: a.csv, compression: fake}}",
        "unknown compression",
    ),
    (
        "sources: {x: {access: a.unknown}}",
        "no reference formulation",
    ),
    (
        "targets: {x: {access: a.nq, type: unknown}}",
        "unknown target type",
    ),
    ("targets: {x: {access: ''}}", "cannot be empty"),
    (
        "m: {x: {s: {value: 'urn:x', function: f}}}",
        "both value and function",
    ),
    (
        "m: {x: {po: [[p, {mapping: x, c: [a, b, c]}]]}}",
        "join condition",
    ),
    (
        "sources: {x: {viewOn: [a.csv~csv, b.csv~csv], fields: {a: $(a)}}}",
        "exactly one source",
    ),
    (
        "sources: {x: {viewOn: [a.csv], fields: {bad_field: $(a)}}}",
        "alphanumeric",
    ),
    (
        "sources: {x: {viewOn: [a.csv], fields: {a: $(a)}, annotations: [{notNull: b}]}}",
        "undefined field",
    ),
    (
        "sources: {x: {viewOn: [a.csv], fields: {a: {iterator: x}}}}",
        "nested fields",
    ),
];

#[test]
fn invalid_documents_report_specific_errors() {
    for &(input, expected) in INVALID {
        let diagnostic = translate(input).expect_err(input);
        assert!(
            diagnostic.contains(expected),
            "{input:?}: {diagnostic:?} does not contain {expected:?}"
        );
    }
    println!(
        "Original library checks: {} negative examples passed.",
        INVALID.len()
    );
}

#[test]
fn cli_reports_bad_arguments_and_read_failures_without_output() {
    let binary = env!("CARGO_BIN_EXE_yarrrml-translator");
    for (args, message) in [
        (vec![], "usage:"),
        (vec!["one", "two"], "usage:"),
        (vec!["missing/yarrrml_fixture.yml"], "cannot read"),
    ] {
        let result = Command::new(binary).args(args).output().unwrap();
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8_lossy(&result.stderr).contains(message));
    }
}

#[test]
fn cli_withholds_output_even_after_generating_some_rules() {
    let binary = env!("CARGO_BIN_EXE_yarrrml-translator");
    let path = std::env::temp_dir().join(format!("yarrrml-invalid-{}.yml", std::process::id()));
    std::fs::write(
        &path,
        "m: { first: { s: 'urn:first' }, second: { po: [[p, {mapping: absent}]] } }",
    )
    .unwrap();
    let result = Command::new(binary).arg(&path).output();
    std::fs::remove_file(path).unwrap();
    let result = result.unwrap();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("undefined mapping"));
}

#[test]
fn yaml_core_tags_and_explicit_scalar_keys() {
    let graph = success(
        r#"
%YAML 1.2
---
? mappings
:
  ? record
  :
    s: urn:record
    po:
      - [urn:label, !!str TRUE]
      - [urn:number, !!float '1']
...
"#,
    );
    assert!(graph.contains(r#"<http://w3id.org/rml/constant> "TRUE" ."#));
    assert!(graph.contains(r#""1"^^<http://www.w3.org/2001/XMLSchema#double>"#));
}
