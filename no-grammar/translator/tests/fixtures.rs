use oxrdf::{Graph, Triple};
use oxttl::TurtleParser;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn canonical(turtle: &[u8], base: &str) -> Result<String, String> {
    let parser = TurtleParser::new()
        .with_base_iri(base)
        .map_err(|error| error.to_string())?;
    let mut graph = Graph::new();
    for triple in parser.for_reader(turtle) {
        let triple = triple.map_err(|error| error.to_string())?;
        // The parser and canonicalizer use different releases of the RDF model.
        let triple: Triple = triple
            .to_string()
            .parse::<Triple>()
            .map_err(|error| error.to_string())?;
        graph.insert(&triple);
    }
    rdf_canon::canonicalize_graph(&graph).map_err(|error| error.to_string())
}

fn case_directories(path: &Path) -> Vec<PathBuf> {
    let mut cases = Vec::new();
    for entry in fs::read_dir(path).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            if entry.path().join("mapping.yml").is_file() {
                cases.push(entry.path());
            }
            cases.extend(case_directories(&entry.path()));
        }
    }
    cases
}

fn note<'a>(instructions: &'a str, label: &str) -> Option<&'a str> {
    instructions
        .lines()
        .find_map(|line| line.strip_prefix(label))
        .map(str::trim)
}

fn difference(actual: &str, expected: &str) -> String {
    let actual_lines = actual.lines().collect::<BTreeSet<_>>();
    let expected_lines = expected.lines().collect::<BTreeSet<_>>();
    let missing = expected_lines
        .difference(&actual_lines)
        .take(4)
        .copied()
        .collect::<Vec<_>>();
    let extra = actual_lines
        .difference(&expected_lines)
        .take(4)
        .copied()
        .collect::<Vec<_>>();
    format!(
        "{} vs {} triples; missing {missing:?}; extra {extra:?}",
        actual_lines.len(),
        expected_lines.len()
    )
}

#[test]
fn specification_fixtures() {
    let suite = Path::new(env!("CARGO_MANIFEST_DIR")).join("../spec-examples");
    let index = fs::read_to_string(suite.join("examples.md")).unwrap();
    let indexed: BTreeSet<_> = index
        .lines()
        .filter_map(|line| line.split_once("](")?.1.split_once("/)")?.0.into())
        .collect();
    let cases = case_directories(&suite);
    let completed = cases
        .iter()
        .filter(|path| path.join("README.md").is_file())
        .collect::<BTreeSet<_>>();
    let discovered: BTreeSet<_> = completed
        .iter()
        .map(|path| path.file_name().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(indexed, discovered);

    let executable = std::env::var_os("YARRRML_TEST_BINARY")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_yarrrml-translator").into());
    let mut passed = [0; 2];
    let mut failed = [Vec::new(), Vec::new()];
    let mut unverified = [Vec::new(), Vec::new()];
    let mut original_warnings = 0;
    let mut original_warning_failures = Vec::new();
    let mut originals_passed = 0;
    let mut originals_unverified = Vec::new();
    for path in completed {
        let case = path.file_name().unwrap().to_str().unwrap();
        let instructions = fs::read_to_string(path.join("README.md")).unwrap();
        let negative = match note(&instructions, "**Error expected?**") {
            Some("No") => 0,
            Some("Yes") => 1,
            _ => {
                unverified[0].push(format!("{case}: undocumented expected status"));
                continue;
            }
        };
        let output = Command::new(&executable)
            .current_dir(&suite)
            .arg(path.join("mapping.yml"))
            .output()
            .unwrap();
        let diagnostics = String::from_utf8_lossy(&output.stderr);
        if negative == 1 {
            unverified[1].push(format!(
                "{case}: no diagnostic expectation configured in suite runner"
            ));
            continue;
        }
        let expected_warning = note(&instructions, "**Warning expected?**");
        if !output.status.success()
            || expected_warning
                .is_some_and(|expected| (expected == "Yes") != diagnostics.contains("warning:"))
        {
            failed[0].push(format!("{case}: status {}; {diagnostics}", output.status));
        } else {
            let base = note(&instructions, "**Default Base IRI**:").unwrap();
            let expected = fs::read(path.join("mapping.ttl"))
                .map_err(|error| error.to_string())
                .and_then(|reference| canonical(&reference, base));
            match (canonical(&output.stdout, base), expected) {
                (Ok(actual), Ok(expected)) if actual == expected => passed[0] += 1,
                (Ok(actual), Ok(expected)) => {
                    failed[0].push(format!("{case}: {}", difference(&actual, &expected)))
                }
                (Err(error), _) => {
                    failed[0].push(format!("{case}: invalid generated Turtle: {error}"))
                }
                (_, Err(error)) => unverified[0].push(format!("{case}: reference: {error}")),
            }
        }

        let original = path.join("spec");
        if original.join("mapping.yml").is_file() {
            let base = note(&instructions, "**Default Base IRI**:").unwrap();
            let output = Command::new(&executable)
                .current_dir(&suite)
                .arg(original.join("mapping.yml"))
                .output()
                .unwrap();
            let warning = if instructions
                .contains("on its own gives a warning: a document without mappings")
            {
                Some("document has no mappings")
            } else if instructions.contains(
                "on its own gives a warning: a mapping without a source that uses references",
            ) {
                Some("uses references without a source")
            } else {
                None
            };
            if let Some(warning) = warning {
                if output.status.success()
                    && String::from_utf8_lossy(&output.stderr).contains(warning)
                {
                    original_warnings += 1;
                } else {
                    original_warning_failures.push(format!("{case}: expected {warning:?}"));
                }
            }
            let result = if !output.status.success() {
                Err(format!(
                    "translation rejected excerpt: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ))
            } else {
                (|| {
                    let actual = canonical(&output.stdout, base)?;
                    let reference = fs::read(original.join("mapping.ttl"))
                        .map_err(|error| error.to_string())?;
                    let expected = canonical(&reference, base)?;
                    if actual == expected {
                        Ok(())
                    } else {
                        Err(format!(
                            "raw graphs differ ({} vs {} triples)",
                            actual.lines().count(),
                            expected.lines().count()
                        ))
                    }
                })()
            };
            match result {
                Ok(()) => originals_passed += 1,
                Err(reason) => originals_unverified.push(format!("{case}: {reason}")),
            }
        }
    }

    println!(
        "Original excerpts, counted separately: {originals_passed} equivalent, {} unverified",
        originals_unverified.len()
    );
    for case in &originals_unverified {
        println!("original {case}");
    }
    for (index, kind) in ["positive", "negative"].into_iter().enumerate() {
        println!(
            "{kind}: {} passed, {} failed, {} unverified",
            passed[index],
            failed[index].len(),
            unverified[index].len()
        );
        for case in &failed[index] {
            println!("failed {case}");
        }
        for case in &unverified[index] {
            println!("unverified {case}");
        }
    }
    println!(
        "Documented original warnings: {original_warnings} passed, {} failed",
        original_warning_failures.len()
    );
    assert!(
        original_warning_failures.is_empty(),
        "{original_warning_failures:?}"
    );
    assert!(failed.iter().all(Vec::is_empty));
    assert!(unverified.iter().all(Vec::is_empty));
    assert_eq!(passed.iter().sum::<usize>(), indexed.len());
}
