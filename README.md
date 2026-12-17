# YARRRML AutoRust

**Four usable YARRRML-to-RML command-line translators written in Rust.** Each implementation was generated independently with an LLM and can translate your own YARRRML files into RML mappings in Turtle. The included benchmark compares all four translators across 260 fixtures using the YARRRML test suite's normalization rules.

[Translate a file](#translate-a-file) · [Reproduce the results](#reproduce-the-results) · [Failure report](evaluation/REPORT.md) · [Module summary](evaluation/rml-coverage-results/20261216-130033-674206/summary.csv) · [Case results](evaluation/rml-coverage-results/20261216-130033-674206/cases.csv)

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

Across **1,040 evaluations**, **1,022 passed** and **18 failed**. The failures comprise eight mapping graph mismatches, seven translation errors and three unexpected warnings on matching graphs. [Failure explanations and evidence](evaluation/REPORT.md)

| Implementation | Material supplied for implementation | Passed | Failed |
| :--- | :--- | ---: | ---: |
| [`full`](implementations/full/) | Full YARRRML specification and schema | 254 / 260 | 6 |
| [`full+compliance`](implementations/full+compliance/) | Full specification, schema and YARRRML compliance cases | 258 / 260 | 2 |
| [`no-algorithm`](implementations/no-algorithm/) | Specification without the translation algorithm, with the schema | 252 / 260 | 8 |
| [`no-grammar`](implementations/no-grammar/) | Specification without the grammar or schema | 258 / 260 | 2 |

The comparison covers RML Core, I/O, I/O Registry, Collections and Containers, Functions, and Logical Views. The scores measure agreement with the reference mapping and warning expectations. The experiment stops at mapping generation. [Results by module](evaluation/REPORT.md#results-by-module)

## Reproduce the results

Install Rust with Cargo, Python 3.10 or later, and uv. The repository was re-run with Rust and Cargo 1.100.1, Python 3.15.2 and uv 0.13.3. Cargo uses each translator's lockfile and uv installs the runner's pinned `rdflib==7.6.0`. The first run may need network access to fetch dependencies. [Rust installation](https://rustup.rs/) · [uv installation](https://docs.astral.sh/uv/getting-started/installation/)

Clone the repository if you need a fresh checkout.

```sh
git clone https://github.com/citiususc/yarrrml-autorust.git
cd yarrrml-autorust
```

From the repository root, run the baseline verification.

```sh
./evaluation/verify_baseline.sh
```

The verifier runs all four translators and compares `summary.csv` and `cases.csv` with the checked-in baseline. It expects the runner to exit with status `1` because the baseline includes known failures. The verifier exits with status `0` when both CSVs match and prints where it saved the new run. [Verification script](evaluation/verify_baseline.sh)

The runner uses the repository's copy of the YARRRML test suite comparator, pinned to upstream commit `6e65c8a`. [Local comparator](evaluation/rml_compare.py) · [Upstream source](https://github.com/kg-construct/yarrrml/blob/6e65c8ae1ac00080285a88e2f518461ff77839ec/test-cases/tools/rml_compare.py)

To iterate on one implementation or module, run a smaller selection. Repeat either filter to select multiple values.

```sh
uv run --script evaluation/run_rml_coverage.py \
  --implementation full+compliance \
  --module rml-fnml
```

Use `--no-build` to reuse existing release binaries. Without `--output-dir`, the runner creates a timestamped directory under `evaluation/rml-coverage-results/`.

## Read the results

| File | What it shows |
| :--- | :--- |
| [`summary.csv`](evaluation/rml-coverage-results/20261216-130033-674206/summary.csv) | One row per translator and RML module, with totals and failure counts |
| [`cases.csv`](evaluation/rml-coverage-results/20261216-130033-674206/cases.csv) | One row per translator and test case, with the graph result, exit code, warnings and artifact path |
| [`failure-details.csv`](evaluation/failure-details.csv) | Cause and evidence for each of the 18 failed tests |
| [Baseline artifacts](evaluation/rml-coverage-results/20261216-130033-674206/) | Build logs, generated Turtle and diagnostics |

In `summary.csv`, subtract `failed` from `total` to get the number of passes. For example, `full+compliance` passed **63 of 65** cases in `rml-io`.

To see which two failed, filter `cases.csv` by `implementation=full+compliance` and `module=rml-io`. `RMLSTC0003` has `status=mismatch` because its mapping graph differs from the reference. `RMLTTC0005b` has `status=normalized` because the graph matches after normalization, but `warning_mismatch=True` because it emitted an unexpected warning.

The `artifacts` path in `cases.csv` is relative to the run directory and leads to `actual.ttl` and `stderr.log`. The input and reference mapping are under `evaluation/rml-coverage/<module>/<case>/`.

