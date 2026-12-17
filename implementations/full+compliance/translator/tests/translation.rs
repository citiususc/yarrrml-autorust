#[allow(dead_code)]
#[path = "support/turtle.rs"]
mod turtle;

use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};
use yarrrml_translator::translate;

fn graph(input: &str, expected: &str) {
    let output = translate(input).unwrap();
    assert!(output.warnings.is_empty(), "{:?}", output.warnings);
    let output = turtle::parse(&output.turtle).unwrap();
    let expected = turtle::parse(expected).unwrap();
    turtle::isomorphic(&output, &expected).unwrap();
}

#[test]
fn expands_term_prefixes_and_keeps_source_references() {
    graph(
        r#"
prefixes: { vocab: https://v.example/ }
ruleBase: https://rules.example/map#discarded
base: https://data.example/
sources:
  rows: [table.csv~csv]
m:
  "example map":
    source: rows
    s: vocab:{$(vocab:id)}
    po:
      - [vocab:kind, "vocab\\:plain"]
"#,
        r#"
@prefix rml: <http://w3id.org/rml/> .
<https://rules.example/map#example%20map> a rml:TriplesMap ;
    rml:baseIRI <https://data.example/> ;
    rml:logicalSource <https://rules.example/map#rows> ;
    rml:subjectMap [ rml:template "https://v.example/\\{{vocab:id}\\}" ] ;
    rml:predicateObjectMap [
        rml:predicateMap [ rml:constant <https://v.example/kind> ] ;
        rml:objectMap [ rml:constant "vocab:plain" ]
    ] .
<https://rules.example/map#rows> a rml:LogicalSource ;
    rml:source [ a rml:FilePath ; rml:path "table.csv" ; rml:root rml:MappingDirectory ] ;
    rml:referenceFormulation rml:CSV .
"#,
    );
}

#[test]
fn combines_nested_functions_a_collection_a_target_and_an_inverse_join() {
    let input = r#"
ruleBase: https://rules.example/
prefixes: { v: https://v.example/ }
targets:
  archive: [result.ttl, turtle, gzip]
mappings:
  record:
    sources: [a.csv~csv, b.csv~csv]
    subjects:
      value: v:record/$(key)
      targets: archive
    po:
      - p: v:inGroup
        i: v:contains
        o:
          mapping: group
          condition: [$(groupKey), $(key)]
      - p: v:labels
        o:
          list:
            - fn: toUpperCase
              pms:
                - pm: input
                  v: {fn: toLowerCase, pms: [[input, $(label)]]}
            - 12e2
        graphs: [defaultGraph, v:archive]
  group:
    sources: groups.csv~csv
    subjects: v:group/$(key)
"#;
    let translation = translate(input).unwrap();
    assert!(translation.warnings.is_empty());
    let out = translation.turtle;
    turtle::parse(&out).unwrap();
    assert!(out.contains("<https://rules.example/#record_0>"));
    assert!(out.contains("<https://rules.example/#record_1>"));
    assert!(out.contains("<https://rules.example/#record_inverse_0>"));
    for token in [
        "parentTriplesMap",
        "childMap",
        "parentMap",
        "logicalTarget",
        "gather",
        "12e2",
        "toUpperCase",
        "toLowerCase",
        "defaultGraph",
    ] {
        assert!(out.contains(token), "{token}");
    }
}

#[test]
fn accepts_anchors_flow_continuation_and_empty_graph_entries() {
    let out = translate(
        r#"
%YAML 1.2
---
sources:
  shared: &file
    access: records.csv
mappings:
  alias:
    sources: *file
    s: https://e.example/item
    graphs:
      -
      - defaultGraph
    po: [
      [schema:name, "line one
        line two"],
      [schema:value, !!str 33],
    ]
...
"#,
    )
    .unwrap();
    assert!(out.warnings.is_empty());
    turtle::parse(&out.turtle).unwrap();
    assert!(out.turtle.contains("\"line one line two\""));
    assert!(out.turtle.contains("\"33\" ."));
    assert!(out.turtle.contains("rml/BlankNode"));
    assert!(out.turtle.contains("rml/defaultGraph"));
}

#[test]
fn folds_yaml_scalars_and_honors_explicit_indentation() {
    let output = translate(
        r#"
mappings:
  ? item
  :
    s: https://v.example/item
    po:
      - p: schema:name
        o: a plain
          continuation
      - p: schema:label
        o: >2-
          first line

          second line
      - [schema:value, !!str null]
"#,
    )
    .unwrap();
    assert!(output.warnings.is_empty());
    turtle::parse(&output.turtle).unwrap();
    for text in [
        "\"a plain continuation\"",
        "\"first line\\nsecond line\"",
        "\"null\"",
    ] {
        assert!(output.turtle.contains(text), "{text}");
    }
}

#[test]
fn warning_is_separate_from_graph_generation() {
    let out = translate(
        r#"
mappings:
  example:
    subject: https://first.example/item
    s: https://last.example/$(item)
    typo: ignored
"#,
    )
    .unwrap();
    assert_eq!(out.warnings.len(), 3);
    assert!(out.turtle.contains("last.example"));
    assert!(!out.turtle.contains("first.example"));
}

#[test]
fn invalid_inputs_return_specific_errors() {
    for (input, message) in [
        ("mappings: { x: { s: 'https://e/$(a(b))' } }","unescaped '('"),
        ("mappings: { x: { s: 'https://e/$(name)~unknown' } }","invalid type"),
        ("mappings: { x: { s: 'https://e/x', po: [[a, {gatherAs: bag}]] } }","requires both gather and gatherAs"),
        ("mappings: { x: { s: {fn: 'toUpperCase(input = name)'} } }","invalid function"),
        ("mappings: { x: { s: null, s: null } }","duplicate YAML key"),
        ("mappings: { x: { sources: *missing } }","unknown anchor"),
        ("ruleBase: ../rules","absolute IRI"),
        ("sources: { view: {viewOn: [list.json~jsonpath, '$[*]'], fields: {'bad-key': '$(a)'} } }","invalid field name"),
    ] {
        let error = translate(input).unwrap_err();
        assert!(error.contains(message),"{input}: {error}");
    }
}

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "yarrrml-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn cli_handles_another_working_directory_and_never_opens_data() {
    let temp = Temp::new();
    fs::write(
        temp.0.join("rules.yml"),
        r#"
mappings:
  row:
    sources: this-file-is-absent.csv~csv
    subjects: https://example.net/$(id)
    po:
      - [schema:name, $(name)]
"#,
    )
    .unwrap();
    let run = |arg| {
        Command::new(env!("CARGO_BIN_EXE_yarrrml-translator"))
            .current_dir(&temp.0)
            .arg(arg)
            .output()
            .unwrap()
    };
    let valid = run("rules.yml");
    assert!(valid.status.success());
    assert!(valid.stderr.is_empty());
    turtle::parse(std::str::from_utf8(&valid.stdout).unwrap()).unwrap();

    let read_error = run("missing.yml");
    assert!(!read_error.status.success());
    assert!(read_error.stdout.is_empty());
    assert!(String::from_utf8_lossy(&read_error.stderr).contains("cannot read"));

    fs::write(
        temp.0.join("invalid.yml"),
        "mappings: { row: {sources: unknown_source} }",
    )
    .unwrap();
    let invalid = run("invalid.yml");
    assert!(!invalid.status.success());
    assert!(invalid.stdout.is_empty());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("undefined source"));
}
