mod support;

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn discover(root: &Path, cases: &mut Vec<PathBuf>) {
    if root.join("README.md").is_file() && root.join("mapping.yml").is_file() {
        cases.push(root.to_owned());
    }
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() && entry.file_name() != "spec" {
            discover(&entry.path(), cases);
        }
    }
}

#[test]
fn supplied_examples() {
    let Some(suite) = env::var_os("YARRRML_SPEC_EXAMPLES") else {
        eprintln!("external suite skipped: YARRRML_SPEC_EXAMPLES is unset");
        return;
    };
    let suite = fs::canonicalize(suite).unwrap();
    let mut cases = Vec::new();
    discover(&suite, &mut cases);
    cases.sort();
    assert!(!cases.is_empty(), "no example cases found");
    let mut passed = 0;
    let mut failed = Vec::new();
    let mut unverified = Vec::new();
    for case in cases {
        let name = case.file_name().unwrap().to_string_lossy();
        let instructions = fs::read_to_string(case.join("README.md")).unwrap();
        assert!(
            instructions.contains("**Error expected?** No"),
            "unclassified case {name}"
        );
        let mapping = case.join("mapping.yml");
        let binary = env::var_os("YARRRML_TRANSLATOR_BIN")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_yarrrml-translator").into());
        let output = Command::new(binary)
            .arg(&mapping)
            .current_dir(&suite)
            .output()
            .unwrap();
        if !output.status.success()
            || (!output.stderr.is_empty() && instructions.contains("**Warning expected?** No"))
        {
            failed.push(format!(
                "{name}: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
            continue;
        }
        let actual = String::from_utf8(output.stdout).unwrap();
        let reference = match fs::read_to_string(case.join("mapping.ttl")) {
            Ok(reference) => reference,
            Err(error) => {
                unverified.push(format!("{name}: {error}"));
                continue;
            }
        };
        match (support::parse(&actual), support::parse(&reference)) {
            (Ok(actual), Ok(reference)) => {
                if support::isomorphic(actual, reference) {
                    passed += 1;
                } else {
                    failed.push(format!("{name}: RDF graphs differ"));
                }
            }
            (Err(error), _) => failed.push(format!("{name}: generated Turtle: {error}")),
            (_, Err(error)) => unverified.push(format!("{name}: reference Turtle: {error}")),
        }
    }
    println!("Positive passed {passed}, failed {}, unverified {}. Negative passed 0, failed 0, unverified 0.",failed.len(),unverified.len());
    for failure in &failed {
        println!("FAILED {failure}");
    }
    for case in &unverified {
        println!("UNVERIFIED {case}");
    }
    assert!(failed.is_empty() && unverified.is_empty());
}

#[test]
fn graph_comparison_preserves_literal_datatypes_and_blank_node_identity() {
    let parse = |s| support::parse(s).unwrap();
    let left = parse(
        r#"@prefix a: <urn:test:> . a:start a:p [ a:q "1"^^<http://www.w3.org/2001/XMLSchema#integer> ] ."#,
    );
    let same = parse("@prefix b: <urn:test:> . _:different b:q 1 . b:start b:p _:different .");
    let lexical = parse("@prefix b: <urn:test:> . _:different b:q +1 . b:start b:p _:different .");
    let datatype =
        parse("@prefix b: <urn:test:> . _:different b:q 1.0 . b:start b:p _:different .");
    let disconnected = parse("@prefix b: <urn:test:> . _:second b:q 1 . b:start b:p _:first .");
    assert!(support::isomorphic(left.clone(), same));
    assert!(!support::isomorphic(left.clone(), lexical));
    assert!(!support::isomorphic(left.clone(), datatype));
    assert!(!support::isomorphic(left, disconnected));
}
