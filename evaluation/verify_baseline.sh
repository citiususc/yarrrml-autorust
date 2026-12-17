#!/bin/sh
set -eu

evaluation_dir="$(CDPATH= cd "$(dirname "$0")" && pwd)"
baseline="$evaluation_dir/rml-coverage-results/20261216-130033-674206"
run_dir="$(mktemp -d)/run"
status=0

uv run --script "$evaluation_dir/run_rml_coverage.py" --output-dir "$run_dir" || status=$?
if [ "$status" -ne 1 ]; then
    printf 'Expected the runner to exit with status 1 for the known baseline failures. Got %s.\n' "$status" >&2
    exit 1
fi

diff -u "$baseline/summary.csv" "$run_dir/summary.csv"
diff -u "$baseline/cases.csv" "$run_dir/cases.csv"
printf 'Baseline reproduced. Outputs saved in %s\n' "$run_dir"
