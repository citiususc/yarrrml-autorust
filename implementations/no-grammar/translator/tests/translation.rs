use std::io::Write;
use std::process::Command;

use oxttl::TurtleParser;
use yarrrml_translator::{Translation, translate};

fn valid(source: &str) -> Translation {
    let translation = translate(source).expect("YARRRML translation");
    for triple in TurtleParser::new()
        .with_base_iri("https://example.net/mapping.ttl")
        .unwrap()
        .for_reader(translation.turtle.as_bytes())
    {
        triple.expect("valid generated Turtle");
    }
    translation
}

#[test]
fn lexical_forms_and_decorated_constants() {
    let translation = valid(
        r#"
m:
  record:
    po:
      - [rdf:value, [1.50, -05, 2e3, .INF, TRUE, "TRUE", ".INF", "null"]]
      - [rdf:value, 1.50, xsd:decimal]
      - [rdf:value, Hola, es~lang]
"#,
    );
    let turtle = &translation.turtle;
    for (spelling, datatype) in [
        ("1.50", "double"),
        ("-05", "integer"),
        ("2e3", "double"),
        ("INF", "double"),
        ("true", "boolean"),
        ("1.50", "decimal"),
    ] {
        assert!(turtle.contains(&format!(
            "\"{spelling}\"^^<http://www.w3.org/2001/XMLSchema#{datatype}>"
        )));
    }
    for literal in ["TRUE", ".INF", "null"] {
        assert!(turtle.contains(&format!("\"{literal}\" .")));
    }
    assert!(turtle.contains("\"Hola\"@es"));
}

#[test]
fn prefix_expansion_is_local_to_the_start_of_an_expression() {
    let translation = valid(
        r#"
prefixes:
  ex: ../data/
  https: https://wrong.example/
  sp: https://example.net/
base: https://example.net/
ruleBase: https://example.net/mapping.ttl#old
mappings:
  'Málaga #1':
    sources: data.csv~csv
    subjects: ex:item/$(id)~uri
    po:
      - ['https://example.net/p', 'sp: $(id)']
      - [rdf:value, 'sp\:text']
      - [rdf:value, '$(sp:name)']
      - [rdf:value, 'x-{abc}-$(a\)b\:c\\d)']
      - [a, ex:Class]
"#,
    );
    let turtle = &translation.turtle;
    assert!(translation.warnings.is_empty());
    assert!(turtle.contains("<https://example.net/mapping.ttl#Málaga%20%231>"));
    assert!(turtle.contains("\"../data/item/{id}\""));
    assert!(turtle.contains("<http://w3id.org/rml/URI>"));
    assert!(turtle.contains("<https://example.net/p>"));
    assert!(turtle.contains("\"sp: {id}\""));
    assert!(turtle.contains("\"sp:text\""));
    assert!(turtle.contains("\"sp:name\""));
    assert!(turtle.contains(r#""x-\\{abc\\}-{a)b:c\\\\d}""#));
    assert!(turtle.contains("<https://example.net/../data/Class>"));
}

#[test]
fn views_gather_functions_joins_and_targets_compose() {
    let result = valid(
        r#"
sources:
  accounts:
    access: [accounts-a.csv, accounts-b.csv]
    root: cwd
    nullValues: ["NA", ""]
  catalog:
    viewOn: [catalog.xml~xpath, /catalog/item]
    fields:
      id: $(@id)
    annotations:
      - unique: id
  events:
    viewOn: {access: events.json, iterator: '$.data[*]'}
    fields:
      id:
        function: toUpperCase
        parameters: [[input, $($.id)]]
      labels: $($.labels[*])
    innerJoin:
      - parent: catalog
        c: [$(id), $(id)]
        fields:
          catalogKey: $(id)
    annotations:
      - foreignKey: catalogKey
        targetView: catalog
        targetFields: id
targets:
  archive: [data.ttl.gz, turtle, gzip]
m:
  account:
    source: accounts
    s: urn:account:$(id)
  event:
    source: events
    s:
      value: urn:event:$(id)
      t: archive
    c: [$(id), OPEN]
    po:
      - p: rdf:value
        o:
          gatherAs: seq
          gather:
            - mapping: account
              c: [$(catalogKey), $(id)]
            - {bag: $(labels)}
          strategy: cartesianProduct
          empty: true
      - p: rdf:value
        o: {value: X, datatype: '$(datatype)'}
"#,
    );
    assert!(result.warnings.is_empty());
    for name in [
        "#accounts_0",
        "#accounts_1",
        "#account_0",
        "#account_1",
        "#archive",
        "innerJoin",
    ] {
        assert!(result.turtle.contains(name));
    }
    for name in [
        "ForeignKeyAnnotation",
        "cartesianProduct",
        "allowEmptyListAndContainer",
        "parentTriplesMap",
        "datatypeMap",
        "fn/IF",
    ] {
        assert!(result.turtle.contains(name));
    }
    assert_eq!(
        result
            .turtle
            .matches("<http://w3id.org/rml/parentTriplesMap>")
            .count(),
        2
    );
}

#[test]
fn inverse_of_a_join_swaps_sides_and_preserves_run_order() {
    let result = valid(
        r#"
m:
  child:
    source: children.csv~csv
    s: urn:child:$(id)
    po:
      - [rdf:value, $(other)]
      - p: https://example.net/parent
        i: https://example.net/child
        o:
          mapping: parent
          c: [child-$(parentId), parent-$(id)]
  parent:
    source: [fresh.csv~csv, archived.csv~csv]
    s: [urn:parent:$(id), urn:display:$(id)]
"#,
    );
    for index in 0..4 {
        assert!(
            result
                .turtle
                .contains(&format!("<#child_inverse_0_{index}>"))
        );
    }
    assert_eq!(result.turtle.matches("\"child-{parentId}\"").count(), 8);
    assert_eq!(result.turtle.matches("\"parent-{id}\"").count(), 8);
}

#[test]
fn warning_paths_keep_the_graph_available() {
    let result = valid(
        r#"
sources:
  custom:
    type: otherdatabase
    access: jdbc:other:catalog
    iterator: SELECT id FROM sample
    nullValues: [NULL, "NULL"]
m:
  record:
    subject: urn:item:constant
    s: urn:item:$(id)
    typo: true
"#,
    );
    for needle in [
        "unknown database type",
        "YAML null",
        "multiple spellings",
        "unknown key",
        "without a source",
    ] {
        assert!(
            result
                .warnings
                .iter()
                .any(|message| message.contains(needle)),
            "{needle}"
        );
    }
    assert!(result.turtle.contains("\"urn:item:{id}\""));
}

#[test]
fn invalid_documents_report_the_cause() {
    let cases = [
        ("m: {x: {}}", "no content"),
        ("m: {x: null}", "no content"),
        ("m: {x: {sources: unknown}}", "undefined source"),
        ("m: {x: {s: {v: 'urn:x', t: unknown}}}", "undefined target"),
        (
            "m: {x: {po: [{p: rdf:value, o: {mapping: unknown}}]}}",
            "undefined mapping",
        ),
        ("m: {x: {s: value~blank}}", "blank node"),
        ("m: {x: {s: {v: value, type: wrong}}}", "unknown term type"),
        ("m: {x: {s: 'urn:x:$(missing'}}", "unterminated reference"),
        (
            "m: {x: {po: [{p: rdf:value, i: rdf:value, o: plain}], s: 'urn:x'}}",
            "require an IRI object",
        ),
        (
            "m: {x: {po: [{i: rdf:value, o: 'urn:y~iri'}]}}",
            "require a value",
        ),
        (
            "m: {x: {po: [{p: rdf:value, o: {mapping: x, c: [1, 2, 3]}}]}}",
            "join condition",
        ),
        (
            "m: {x: {po: [{p: rdf:value, o: {mapping: x, c: [{f: isNull}, 1]}}]}}",
            "join condition",
        ),
        (
            "targets: {x: {type: invalid, access: out.ttl}}",
            "unknown target type",
        ),
        ("targets: {x: {access: null}}", "missing access"),
        (
            "targets: {x: [out.ttl, turtle, bad]}",
            "unknown compression",
        ),
        ("sources: {x: local.other}", "cannot infer"),
        (
            "sources: {x: {access: [left.csv, right.xml], iterator: /}}",
            "different reference formulations",
        ),
        ("sources: {x: x.json}", "missing iterator"),
        (
            "sources: {x: {access: x.csv, namespaces: {a: 'urn:a:'}}}",
            "require the XPath",
        ),
        (
            "sources: {v: {viewOn: [a.csv~csv, b.csv~csv], fields: {id: '$(id)'}}}",
            "exactly one source",
        ),
        (
            "sources: {v: {viewOn: a.csv~csv, fields: {}}}",
            "requires fields",
        ),
        (
            "sources: {v: {viewOn: a.csv~csv, fields: {bad_field: '$(id)'}}}",
            "not alphanumeric",
        ),
        (
            "sources: {v: {viewOn: a.csv~csv, fields: {field: {iterator: /}}}}",
            "nested fields",
        ),
        (
            "sources: {v: {viewOn: v, fields: {id: '$(id)'}}}",
            "cyclic view",
        ),
        (
            "sources: {v: {viewOn: a.csv~csv, fields: {id: '$(id)'}, annotations: [{unique: missing}]}}",
            "unknown view field",
        ),
        (
            "sources: {v: {viewOn: a.csv~csv, fields: {id: '$(id)'}, annotations: [{primaryKey: id}, {primaryKey: id}]}}",
            "more than one primaryKey",
        ),
        (
            "sources: {v: {viewOn: a.csv~csv, fields: {id: '$(id)'}, annotations: [{unique: id, notNull: id}]}}",
            "exactly one annotation key",
        ),
        (
            "sources: {v: {viewOn: a.csv~csv, fields: {id: '$(id)'}, annotations: [{foreignKey: id}]}}",
            "missing targetView",
        ),
        (
            "sources: {v: {viewOn: a.csv~csv, fields: {id: '$(id)'}, annotations: [{foreignKey: id, targetView: v, targetFields: id}]}}",
            "requires a unique",
        ),
        ("base: ./relative", "absolute IRI"),
        ("ruleBase: ./rules", "absolute IRI"),
        ("prefixes: {'': 'urn:x:'}", "invalid prefix"),
        (
            "m: {x: {s: ['urn:x', 'urn:y']}, x_0: {s: 'urn:z'}}",
            "duplicate rule name",
        ),
        ("m: {x: {s: 'urn:x', s: 'urn:y'}}", "duplicate YAML key"),
        ("m: [", "while parsing"),
        ("{}\n---\n{}", "exactly one YAML document"),
    ];
    for (input, message) in cases {
        match translate(input) {
            Err(error) => assert!(error.contains(message), "{input}: {error}"),
            Ok(_) => panic!("accepted invalid document {input}"),
        }
    }
}

#[test]
fn cli_reports_failure_without_partial_turtle() {
    let binary = env!("CARGO_BIN_EXE_yarrrml-translator");
    let path = std::env::temp_dir().join(format!(
        "yarrrml-translator-test-{}.yml",
        std::process::id()
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    writeln!(
        file,
        "m: {{good: {{s: 'urn:x'}}, bad: {{s: constant~blank}}}}"
    )
    .unwrap();
    drop(file);
    let failed = Command::new(binary).arg(&path).output().unwrap();
    std::fs::remove_file(&path).unwrap();
    let unreadable = Command::new(binary).arg(&path).output().unwrap();
    for output in [failed, unreadable] {
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("error:"));
    }
}

#[test]
fn web_of_things_identifiers_follow_document_order() {
    let result = valid(
        r#"
m:
  sample:
    source: {type: wot, access: 'https://example.net/zero', contentType: application/json, operationType: read, referenceFormulation: jsonpath, iterator: '$'}
    s: urn:item:$(id)
sources:
  joined:
    viewOn: {type: wot, access: 'https://example.net/one', contentType: application/json, operationType: read, referenceFormulation: jsonpath, iterator: '$'}
    fields: {id: '$($.id)'}
    leftJoin:
      - parent: other
        c: ['$(id)', '$(id)']
        fields: {reference: '$(id)'}
  second: {type: wot, access: 'https://example.net/two', contentType: application/json, operationType: read, referenceFormulation: jsonpath, iterator: '$'}
  other:
    viewOn: {type: wot, access: 'https://example.net/three', contentType: application/json, operationType: read, referenceFormulation: jsonpath, iterator: '$'}
    fields: {id: '$($.id)'}
"#,
    );
    let form = "https://www.w3.org/2019/wot/td#hasForm";
    let target = "https://www.w3.org/2019/wot/hypermedia#hasTarget";
    for (index, name) in ["zero", "one", "two", "three"].iter().enumerate() {
        let start = format!("<#propertyAffordance_{index}> <{form}> ");
        let node = result
            .turtle
            .lines()
            .find_map(|line| line.strip_prefix(&start))
            .unwrap()
            .trim_end_matches(" .");
        assert!(result.turtle.contains(&format!(
            "{node} <{target}> \"https://example.net/{name}\" ."
        )));
    }
}

#[test]
fn inverse_of_several_parents_numbers_objects_before_multiplying_sources() {
    let result = valid(
        r#"
m:
  child:
    base: https://example.net/child/
    source: child.csv~csv
    s: urn:child:$(id)
    g: graph
    po:
      - i: childOf
        o: {mapping: [first, second], c: ['$(p)', '$(id)']}
  first:
    source: first.csv~csv
    base: https://example.net/first/
    s: urn:first:$(id)
  second:
    source: [second.csv~csv, third.csv~csv]
    s: urn:second:$(id)
"#,
    );
    for id in ["child_inverse_0", "child_inverse_1_0", "child_inverse_1_1"] {
        assert!(result.turtle.contains(&format!("<#{id}>")));
    }
    assert_eq!(
        result
            .turtle
            .matches("<https://example.net/child/childOf>")
            .count(),
        3
    );
    assert_eq!(
        result
            .turtle
            .matches("<https://example.net/child/graph>")
            .count(),
        4
    );
}
