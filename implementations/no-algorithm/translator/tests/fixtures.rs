use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use oxrdf::{Graph, graph::CanonicalizationAlgorithm};
use oxttl::TurtleParser;

fn graph(turtle: &[u8], base: &str) -> Result<Graph, String> {
    let mut graph = TurtleParser::new()
        .with_base_iri(base)
        .map_err(|error| error.to_string())?
        .for_slice(turtle)
        .collect::<Result<Graph, _>>()
        .map_err(|error| error.to_string())?;
    graph.canonicalize(CanonicalizationAlgorithm::Unstable);
    Ok(graph)
}

fn enumerate(dir: &Path, cases: &mut Vec<PathBuf>) {
    if dir.join("mapping.yml").is_file() {
        cases.push(dir.to_owned());
    }
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() && entry.file_name() != "spec" {
            enumerate(&entry.path(), cases);
        }
    }
}

fn metadata<'a>(readme: &'a str, key: &str) -> Option<&'a str> {
    readme
        .lines()
        .find_map(|line| line.strip_prefix(key))
        .map(str::trim)
}

#[derive(Default, Debug)]
struct Counts {
    passed: usize,
    failed: usize,
    unverified: usize,
}

enum Outcome {
    Passed,
    Failed(String),
    Unverified(String),
}

fn check(case: &Path, instructions: &str, negative: bool) -> Outcome {
    let binary = env::var_os("YARRRML_TEST_BIN")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_yarrrml-translator").into());
    let result = Command::new(binary)
        .current_dir(env::temp_dir())
        .arg(case.join("mapping.yml"))
        .output()
        .unwrap();
    let message = String::from_utf8_lossy(&result.stderr);
    if negative {
        if result.status.success() || !result.stdout.is_empty() || message.trim().is_empty() {
            return Outcome::Failed("expected an error, a diagnostic and empty stdout".into());
        }
        let Some(expected) = metadata(instructions, "**Expected diagnostic**")
            .map(|text| text.trim_start_matches(':').trim())
        else {
            return Outcome::Unverified(
                "error exit confirmed; no documented diagnostic matcher".into(),
            );
        };
        return if message.contains(expected) {
            Outcome::Passed
        } else {
            Outcome::Failed(message.into())
        };
    }
    if !result.status.success() {
        return Outcome::Failed(message.into());
    }
    if metadata(instructions, "**Warning expected?**") == Some("No") && !message.is_empty() {
        return Outcome::Failed(format!("unexpected diagnostic: {message}"));
    }
    let base =
        metadata(instructions, "**Default Base IRI**").map_or("http://example.org/", |base| {
            base.trim_start_matches(':')
                .trim()
                .trim_end_matches('.')
                .trim_matches('`')
        });
    let actual = match graph(&result.stdout, base) {
        Ok(actual) => actual,
        Err(error) => return Outcome::Failed(format!("invalid output Turtle: {error}")),
    };
    let expected = match fs::read(case.join("mapping.ttl")) {
        Ok(turtle) => turtle,
        Err(error) => return Outcome::Unverified(format!("mapping.ttl unavailable: {error}")),
    };
    match graph(&expected, base) {
        Ok(expected) if actual == expected => Outcome::Passed,
        Ok(expected) => {
            let actual_lines: std::collections::BTreeSet<_> =
                actual.to_string().lines().map(str::to_owned).collect();
            let expected_lines: std::collections::BTreeSet<_> =
                expected.to_string().lines().map(str::to_owned).collect();
            Outcome::Failed(format!(
                "graphs differ (actual {} triples, expected {})\n  actual only: {:?}\n  expected only: {:?}",
                actual.len(),
                expected.len(),
                actual_lines
                    .difference(&expected_lines)
                    .take(4)
                    .collect::<Vec<_>>(),
                expected_lines
                    .difference(&actual_lines)
                    .take(4)
                    .collect::<Vec<_>>(),
            ))
        }
        Err(error) => Outcome::Unverified(format!("reference could not be parsed: {error}")),
    }
}

#[test]
fn supplied_spec_examples() {
    let suite = Path::new(env!("CARGO_MANIFEST_DIR")).join("../spec-examples");
    let index = fs::read_to_string(suite.join("examples.md")).unwrap();
    let mut cases = Vec::new();
    enumerate(&suite, &mut cases);
    cases.sort();
    let mut positive = Counts::default();
    let mut negative = Counts::default();
    let mut unstated = 0;
    for case in cases {
        let name = case.file_name().unwrap().to_str().unwrap();
        assert!(
            index.contains(&format!("[{name}]({name}/)")),
            "fixture missing from index: {name}"
        );
        let instructions = fs::read_to_string(case.join("README.md")).unwrap();
        let _input = fs::read_to_string(case.join("mapping.yml")).unwrap();
        let original = case.join("spec/mapping.yml");
        if original.is_file() {
            let _original = fs::read_to_string(original).unwrap();
        }
        let is_negative = match metadata(&instructions, "**Error expected?**") {
            Some("No") => false,
            Some(expectation) if expectation.starts_with("Yes") => true,
            _ => {
                unstated += 1;
                println!("UNVERIFIED {name}: no documented positive or negative expectation");
                continue;
            }
        };
        let counts = if is_negative {
            &mut negative
        } else {
            &mut positive
        };
        match check(&case, &instructions, is_negative) {
            Outcome::Passed => counts.passed += 1,
            Outcome::Failed(error) => {
                counts.failed += 1;
                println!("FAILED {name}: {error}");
            }
            Outcome::Unverified(reason) => {
                counts.unverified += 1;
                println!("UNVERIFIED {name}: {reason}");
            }
        }
    }
    println!("spec-examples positive {positive:?}; negative {negative:?}; unstated {unstated}");
    assert_eq!(positive.failed + negative.failed, 0);
}
