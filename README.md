# YARRRML translator coverage

This repository compares four independent Rust YARRRML-to-RML translators against the same 260 RML coverage fixtures. The [English failure report](REPORT.md) explains the 23 failed implementation–case pairs in the checked-in run. [Failure details](failure-details.csv) links each failed pair to its input, reference mapping, generated mapping and diagnostics.

## Run the suite

Install a stable Rust toolchain with Cargo and [uv](https://docs.astral.sh/uv/). Run from the repository root.

```sh
uv run --script run_rml_coverage.py
```

The runner builds all four binaries in release mode using their Cargo lockfiles. The script metadata pins rdflib for Turtle parsing and graph comparison. Generated and expected mappings are compared after the normalization of the YARRRML test cases, in [rml_compare.py](rml_compare.py) (a copy of [`test-cases/tools/rml_compare.py`](https://github.com/kg-construct/yarrrml/tree/main/test-cases/tools/rml_compare.py) of the YARRRML test cases). The initial dependency download may require network access.

```sh
uv run --script run_rml_coverage.py --implementation full+compliance --module rml-fnml
```

Repeat either filter to select multiple values. Use `--no-build` to reuse existing release binaries, `--output-dir PATH` to choose a new output directory and `--timeout SECONDS` to set the per-case limit. The runner writes its reports before returning exit status `1` for failed cases.

## Repository layout

| Path | Contents |
| --- | --- |
| [full/](full/), [full+compliance/](full+compliance/), [no-algorithm/](no-algorithm/), [no-grammar/](no-grammar/) | Translator sources, lockfiles, original experiment inputs and per-translator tests |
| [rml-coverage/](rml-coverage/) | YARRRML fixtures, expected RML mappings, test data and upstream provenance |
| [run_rml_coverage.py](run_rml_coverage.py) | Build, translate, compare and collect results |
| [rml_compare.py](rml_compare.py) | Normalization and comparison of RML rules, copied from the YARRRML test cases in [kg-construct/yarrrml](https://github.com/kg-construct/yarrrml) |
| [REPORT.md](REPORT.md) and [failure-details.csv](failure-details.csv) | English analysis and per-case evidence |
| [Baseline results](rml-coverage-results/20261216-130033-674206/) | Checked-in CSVs, build logs, generated Turtle and stderr |

Each run writes `summary.csv` with one row per implementation and module, and `cases.csv` with one row per implementation and fixture. The default destination is a new timestamped directory under `rml-coverage-results/`. Git tracks the baseline directory and ignores subsequent default runs and generated Cargo targets.

## Fixture provenance

The case READMEs credit the original RML test cases. The source repositories and exact revisions are listed in [sources.txt](rml-coverage/sources.txt). The [suite README](rml-coverage/README.md) describes how fixtures were selected and generated. Its upstream fixture-generation utilities are outside this snapshot. The checked-in fixtures are sufficient to run the evaluation.
