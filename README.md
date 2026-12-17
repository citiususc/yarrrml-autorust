# YARRRML AutoRust

**Four usable YARRRML-to-RML command-line translators written in Rust.** Each implementation was generated independently with an LLM and can translate your own YARRRML files into RML mappings in Turtle. The included benchmark compares all four translators across 260 fixtures using the YARRRML test suite's normalization rules.

[Translate a file](#translate-a-file) · [Reproduce the results](#reproduce-the-results) · [Failure report](evaluation/REPORT.md) · [Module summary][summary] · [Case results][cases]

## Translate a file

Install Rust with Cargo and run this example from the repository root. It builds the `full+compliance` translator and writes the generated RML mapping to `mapping.ttl`. [Rust installation](https://rustup.rs/)

```sh
cargo run --release --locked \
  --manifest-path implementations/full+compliance/translator/Cargo.toml \
  --bin yarrrml-translator -- \
  evaluation/rml-coverage/rml-core/RMLTC0001b-JSON/mapping.yml > mapping.ttl
```

Replace the example input with your own YARRRML file. Each translator takes one input path, writes Turtle to standard output and sends diagnostics to standard error. The CLI generates the RML mapping for use with an RML processor. See the [baseline results](#baseline-results) for coverage and known differences.

## Repository layout

```text
implementations/
  full/
  full+compliance/
  no-algorithm/
  no-grammar/
evaluation/
  run_rml_coverage.py       Run all four translators and collect results
  verify_baseline.sh        Re-run the experiment and compare both CSVs
  rml_compare.py            Shared RML mapping comparator
  rml-coverage/             RML coverage fixtures and upstream provenance
  rml-coverage-results/     Baseline and local runs
  REPORT.md                 Failure analysis
  failure-details.csv       Evidence for every failed pair
```

[Implementations](implementations/) contains the Rust projects, prompts, specifications and translator-specific tests. [Evaluation](evaluation/) contains the shared fixtures, comparator, runner and results. The cross-implementation experiment is run from the repository root using the commands below.

## Baseline results

Across **1,040 evaluations**, **1,017 passed** and **23 failed**. The failures comprise 13 mapping graph mismatches, seven translation errors and three unexpected warnings on matching graphs. [Failure explanations and evidence](evaluation/REPORT.md)

| Implementation | Material supplied for implementation | Passed | Failed |
| :--- | :--- | ---: | ---: |
| [`full`](implementations/full/) | Full YARRRML specification and schema | 254 / 260 | 6 |
| [`full+compliance`](implementations/full+compliance/) | Full specification, schema and YARRRML compliance cases | 257 / 260 | 3 |
| [`no-algorithm`](implementations/no-algorithm/) | Specification without the translation algorithm, with the schema | 250 / 260 | 10 |
| [`no-grammar`](implementations/no-grammar/) | Specification without the grammar or schema | 256 / 260 | 4 |

The comparison covers RML Core, I/O, I/O Registry, Collections and Containers, Functions, and Logical Views. The scores measure agreement with the reference mapping and warning expectations. The experiment stops at mapping generation. [Results by module](evaluation/REPORT.md#results-by-module)

## Reproduce the results

Install Rust with Cargo, Python 3.10 or later, and uv. The repository was re-run with Rust and Cargo 1.100.1, Python 3.15.2 and uv 0.13.3. Cargo uses each translator's lockfile and uv installs the runner's pinned `rdflib==7.6.0`. The first run may need network access to fetch dependencies. [Rust installation](https://rustup.rs/) · [uv installation](https://docs.astral.sh/uv/getting-started/installation/)

Clone the repository if you need a fresh checkout.

```sh
git clone https://github.com/dachafra/yarrrml-autorust.git
cd yarrrml-autorust
```

From the repository root, run the baseline verification.

```sh
./evaluation/verify_baseline.sh
```

The verifier runs all four translators and compares `summary.csv` and `cases.csv` with the checked-in baseline. It expects the runner to exit with status `1` because the baseline includes known failures. The verifier exits with status `0` when both CSVs match and prints where it saved the new run. [Verification script](evaluation/verify_baseline.sh)

To iterate on one implementation or module, run a smaller selection. Repeat either filter to select multiple values.

```sh
uv run --script evaluation/run_rml_coverage.py \
  --implementation full+compliance \
  --module rml-fnml
```

Use `--no-build` to reuse existing release binaries. Without `--output-dir`, the runner creates a timestamped directory under `evaluation/rml-coverage-results/`.

## Inspect the evidence

| Artifact | What it contains |
| :--- | :--- |
| [`summary.csv`][summary] | One row per implementation and RML module |
| [`cases.csv`][cases] | One row per implementation and fixture, with the graph verdict, exit code, warning status and artifact directory |
| [`failure-details.csv`](evaluation/failure-details.csv) | Root cause and evidence paths for each of the 23 failed pairs |
| [Baseline artifacts](evaluation/rml-coverage-results/20261216-130033-674206/) | Build logs and each translator's `actual.ttl` and `stderr.log` |

For a case in `cases.csv`, resolve its `artifacts` column relative to the run directory. The corresponding input, reference Turtle and case metadata are under `evaluation/rml-coverage/<module>/<case>/`. The evidence paths in `failure-details.csv` are relative to the repository root.

