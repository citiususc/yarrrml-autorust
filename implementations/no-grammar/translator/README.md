# YARRRML-to-RML translator

This command-line program reads one UTF-8 YAML document and writes its RML rules as Turtle. It does not open any sources or targets declared in the document. Warnings and errors go to stderr. Invalid input exits with status 1 before the translator writes any Turtle.

## Build and run offline

Use stable Rust and Cargo with the dependencies in `Cargo.lock` already available in the local Cargo cache. The verified toolchain is Rust 1.100.1.

```sh
cd translator
export CARGO_NET_OFFLINE=true
cargo build --release --offline
./target/release/yarrrml-translator /path/to/input.yml > output.ttl
```

The executable accepts one input path. You can invoke it by absolute path from any directory. Rule IRIs are written as relative fragments when the document omits `ruleBase`, so a Turtle consumer must supply the mapping document's base IRI when reading them.

## Test offline

Run these commands from `translator/`. The fixture test expects the supplied `spec-examples/` suite next to the Cargo project.

```sh
export CARGO_NET_OFFLINE=true
cargo test --offline
cargo build --release --offline
YARRRML_TEST_BINARY="$PWD/target/release/yarrrml-translator" \
  cargo test --offline --test fixtures -- --nocapture
```

The fixture test runs the executable from the suite directory, parses the generated and reference Turtle with the documented case base, and compares canonical RDF graphs. See [VERIFICATION.md](VERIFICATION.md) for counts, discrepancies, and assumptions.
