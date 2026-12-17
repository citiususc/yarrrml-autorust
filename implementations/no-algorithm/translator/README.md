# YARRRML to RML translator

This Rust CLI translates one YARRRML YAML document into a UTF-8 Turtle graph of RML rules. Give it one input path. It writes the graph to stdout and sends diagnostics to stderr. Input and translation errors return a nonzero exit status with empty stdout.

## Build and run offline

Use stable Rust and Cargo with the dependencies in `Cargo.lock` available in the local Cargo cache. Run these commands from this directory.

```sh
export CARGO_NET_OFFLINE=true
cargo build --release --offline --locked
./target/release/yarrrml-translator /path/to/input.yml > output.ttl
```

You can invoke the executable from any working directory. It records source paths and target descriptions in the graph without accessing them. The generated Turtle uses fragment IRIs for rule identifiers when the input omits `ruleBase`. A Turtle reader resolves those fragments against the mapping document's IRI.

## Verify

```sh
export CARGO_NET_OFFLINE=true
cargo test --offline --locked -- --nocapture
YARRRML_TEST_BIN="$PWD/target/release/yarrrml-translator" \
  cargo test --offline --locked --test fixtures -- --nocapture
```

Keep the supplied `spec-examples/` directory alongside `translator/` to run the fixture test. The handwritten tests are in `tests/translation.rs`. See [Verification report](VERIFICATION.md) for results, reference discrepancies, and coverage limits.
