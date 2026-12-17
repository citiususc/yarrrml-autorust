#[path = "support/turtle.rs"]
mod turtle;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn discover(dir: &Path, cases: &mut Vec<PathBuf>) {
    let mut dirs: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap()).collect();
    dirs.sort_by_key(|e| e.file_name());
    if dirs
        .iter()
        .any(|e| e.file_name() == "mapping.yml" && e.file_type().unwrap().is_file())
    {
        cases.push(dir.into());
    }
    for entry in dirs {
        if entry.file_type().unwrap().is_dir() {
            discover(&entry.path(), cases);
        }
    }
}

#[derive(Default)]
struct Count {
    positive: [usize; 3],
    negative: [usize; 3],
}

fn negative_diagnostic(case: &str) -> Option<&'static str> {
    Some(match case {
        "BASE-004" | "BASE-005" | "BASE-006" => "absolute IRI",
        "BASE-016" => "duplicate rule name",
        "COND-011" => "cannot have mapping or combination conditions",
        "CONF-001" | "TGT-004" => "target access requires a value",
        "CONF-002" => "invalid type",
        "DS-003" => "source access requires a value",
        "DS-005" => "different reference formulations",
        "DS-014" | "DS-015" => "no reference formulation specified or derivable",
        "DS-030" | "TGT-032" => "unknown compression",
        "DS-032" | "DS-038" | "VIEW-005" => "undefined source",
        "VIEW-004" | "VIEW-017" => "requires fields",
        "VIEW-011" => "invalid field name",
        "VIEW-012" => "field requires a value or nested fields",
        "VIEW-018" | "VIEW-019" => "join field requires a value and cannot have nested fields",
        "VIEW-026" => "requires one annotation key",
        "VIEW-027" => "multiple annotation keys",
        "VIEW-028" | "VIEW-031" => "unknown annotation field",
        "VIEW-029" => "annotation targetView requires a value",
        "VIEW-030" => "annotation field requires a value",
        "VIEW-032" => "target field count must match",
        "VIEW-033" => "target fields require a unique or primary key annotation",
        "VIEW-034" => "multiple primary keys",
        "VIEW-036" | "VIEW-037" | "VIEW-038" => "viewOn must describe exactly one source",
        "GRAPH-015" | "PO-024" | "SUBJ-007" => "blank node cannot have a constant value",
        "GRAPH-016" | "PO-037" => "for a referencing object must be constant",
        "GRAPH-017" | "PO-028" | "PO-035" | "PO-036" => "inverse predicate requires a value",
        "JOIN-001" | "JOIN-010" => "join condition must be a child/parent expression pair",
        "JOIN-009" => "join condition must have exactly two expressions",
        "MAP-007" => "undefined mapping",
        "MAP-008" | "MAP-009" => "has no content",
        "PO-022" => "inverse predicate cannot have a literal object",
        "TERMT-010" => "undefined target",
        "PFX-007" | "PFX-013" => "invalid prefix name",
        "TGT-003" => "invalid target type",
        _ => return None,
    })
}

fn expected(notes: &str, question: &str) -> Option<bool> {
    let answer = notes
        .lines()
        .find_map(|line| line.strip_prefix(question))?
        .trim();
    match answer.to_ascii_lowercase().as_str() {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

#[test]
#[ignore = "requires the supplied experiment suites beside the Cargo project"]
fn verify_supplied_cases() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut counts: BTreeMap<String, Count> = BTreeMap::new();
    let mut originals = [0; 3];
    let mut normalized = 0;
    for suite in ["spec-examples", "yarrrml-compliance"] {
        let mut cases = Vec::new();
        discover(&root.join(suite), &mut cases);
        for case in cases {
            let label = case.strip_prefix(root).unwrap().display().to_string();
            let input = case.join("mapping.yml");
            let run = Command::new(env!("CARGO_BIN_EXE_yarrrml-translator"))
                .current_dir(root)
                .arg(&input)
                .output()
                .unwrap();
            let stderr = String::from_utf8_lossy(&run.stderr);
            let graph_result = || -> Result<(turtle::Graph, turtle::Graph), String> {
                if !run.status.success() {
                    return Err(stderr.trim().into());
                }
                let generated =
                    turtle::parse(std::str::from_utf8(&run.stdout).map_err(|e| e.to_string())?)
                        .map_err(|e| format!("generated Turtle: {e}"))?;
                let reference = fs::read_to_string(case.join("mapping.ttl"))
                    .map_err(|e| format!("reference unavailable: {e}"))?;
                let reference =
                    turtle::parse(&reference).map_err(|e| format!("reference Turtle: {e}"))?;
                Ok((generated, reference))
            };
            if suite == "spec-examples" && case.file_name().unwrap() == "spec" {
                match graph_result()
                    .and_then(|(generated, reference)| turtle::isomorphic(&generated, &reference))
                {
                    Ok(()) => originals[0] += 1,
                    Err(error) if error.starts_with("reference ") => {
                        originals[2] += 1;
                        println!("ORIGINAL UNVERIFIED {label}: {error}");
                    }
                    Err(error) => {
                        originals[1] += 1;
                        println!("ORIGINAL DIFFERENCE {label}: {error}");
                    }
                }
                continue;
            }
            let notes = fs::read_to_string(case.join("README.md")).unwrap_or_default();
            let error_expected = expected(&notes, "**Error expected?**");
            let warning_expected = expected(&notes, "**Warning expected?**");
            let section = if suite == "spec-examples" {
                suite.into()
            } else {
                case.parent()
                    .unwrap()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            };
            let count = counts.entry(section).or_default();
            match error_expected {
                Some(true) => {
                    let case_id = case.file_name().unwrap().to_string_lossy();
                    let Some(diagnostic) = negative_diagnostic(&case_id) else {
                        count.negative[2] += 1;
                        println!("UNVERIFIED {label}: no documented error matcher");
                        continue;
                    };
                    if !run.status.success()
                        && run.stdout.is_empty()
                        && stderr.starts_with("error:")
                        && stderr.contains(diagnostic)
                    {
                        count.negative[0] += 1;
                        println!("NEGATIVE {label}: {}", stderr.trim());
                    } else {
                        count.negative[1] += 1;
                        println!(
                            "FAIL {label}: expected {diagnostic:?} and empty stdout; stderr was {}",
                            stderr.trim()
                        );
                    }
                }
                Some(false) => {
                    match graph_result() {
                        Ok((generated, reference))
                            if warning_expected
                                .is_none_or(|expected| expected == stderr.contains("warning:")) =>
                        {
                            match turtle::isomorphic(&generated, &reference) {
                                Ok(()) => count.positive[0] += 1,
                                Err(error) => {
                                    count.positive[1] += 1;
                                    let inferred = turtle::isomorphic(
                                        &generated.without_inferred_rml_triples(),
                                        &reference.without_inferred_rml_triples(),
                                    );
                                    if inferred.is_ok() {
                                        normalized += 1;
                                    }
                                    println!("FAIL {label}: {error} (after RML inference normalization: {})",
                                    inferred.err().unwrap_or_else(|| "isomorphic".to_owned()));
                                }
                            }
                        }
                        Ok(_) => {
                            count.positive[1] += 1;
                            println!(
                                "FAIL {label}: warning expectation differs: {}",
                                stderr.trim()
                            );
                        }
                        Err(error) if error.starts_with("reference ") => {
                            count.positive[2] += 1;
                            println!("UNVERIFIED {label}: {error}");
                        }
                        Err(error) => {
                            count.positive[1] += 1;
                            println!("FAIL {label}: {error}");
                        }
                    }
                }
                None => {
                    count.positive[2] += 1;
                    println!("UNVERIFIED {label}: missing error expectation");
                }
            }
        }
    }
    let strict_failures: usize = counts.values().map(|count| count.positive[1]).sum();
    let negative_failures: usize = counts.values().map(|count| count.negative[1]).sum();
    let unverified: usize = counts
        .values()
        .map(|count| count.positive[2] + count.negative[2])
        .sum();
    for (suite, count) in counts {
        println!(
            "| {suite} | {} | {} | {} | {} | {} | {} |",
            count.positive[0],
            count.positive[1],
            count.positive[2],
            count.negative[0],
            count.negative[1],
            count.negative[2]
        );
    }
    println!("Original examples, excluded from suite counts: {originals:?}");
    println!("Additional isomorphisms after RML inference normalization: {normalized}");
    let allowed = if std::env::var_os("YARRRML_STRICT_GRAPHS").is_some() {
        0
    } else {
        normalized
    };
    assert_eq!(
        strict_failures, allowed,
        "unexpected graph or warning differences"
    );
    assert_eq!(negative_failures, 0, "unexpected invalid-input outcomes");
    assert_eq!(unverified, 0, "unverified completed fixtures");
}

#[test]
fn graph_isomorphism_checks_terms_and_blank_node_identity() {
    let a = turtle::parse(r#"@prefix e: <http://e/> . e:x e:p [ e:q "1"^^<http://www.w3.org/2001/XMLSchema#integer> ] ."#).unwrap();
    let b =
        turtle::parse(r#"_:label <http://e/q> 1 . <http://e/x> <http://e/p> _:label ."#).unwrap();
    let c =
        turtle::parse(r#"_:label <http://e/q> "1" . <http://e/x> <http://e/p> _:label ."#).unwrap();
    let d =
        turtle::parse(r#"_:label <http://e/q> 1 . <http://e/x> <http://e/p> _:other ."#).unwrap();
    assert!(turtle::isomorphic(&a, &b).is_ok());
    assert!(turtle::isomorphic(&a, &c).is_err());
    assert!(turtle::isomorphic(&a, &d).is_err());
}
