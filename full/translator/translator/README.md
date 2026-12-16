# YARRRML-to-RML translator

This Rust project reads one UTF-8 YARRRML document and writes its RML mapping graph as Turtle. It translates rules without opening their data sources, running their functions, or contacting their targets.

YAML syntax is handled by `yaml-rust2`, RDF terms by `oxrdf`, and Turtle serialization and parsing by `oxttl`. The project owns the YARRRML translation rules and preserves YAML numeric spellings for use as RDF literal lexical forms.

## Build and run

With a stable Rust toolchain installed, fetch the locked dependencies from this directory once if they are absent from Cargo's cache:

```sh
cargo fetch --locked
```

With those dependencies cached, build and run offline:

```sh
export CARGO_NET_OFFLINE=true
cargo build --release --offline --locked
./target/release/yarrrml-translator path/to/input.yml > output.ttl
```

The executable accepts one input path. It can be invoked from any working directory. Successful translation sends warnings to stderr and writes only the mapping graph to stdout. Input and translation errors produce a diagnostic and leave stdout empty.

Relative rule identifiers are emitted as Turtle IRI references when the document omits `ruleBase`. The Turtle document's location then supplies the rule identifier base. Mapping `base` is separate and is emitted as `rml:baseIRI`. Relative source and target paths use the specified RML file root. The program does not rewrite these paths to local absolute paths.

## Test

```sh
export CARGO_NET_OFFLINE=true
cargo test --offline --locked
```

To include the supplied suite, set `YARRRML_SPEC_EXAMPLES` to an absolute path to the original `spec-examples` directory. From this checkout layout:

```sh
export CARGO_NET_OFFLINE=true
cargo build --release --offline --locked
YARRRML_SPEC_EXAMPLES="$(cd ../../full/spec-examples && pwd)" \
YARRRML_TRANSLATOR_BIN="$PWD/target/release/yarrrml-translator" \
cargo test --offline --locked -- --nocapture
```

The fixture harness invokes the executable from the fixture directory and compares its result with `mapping.ttl` using OxRDF’s RDFC-1.0 canonicalization. It can also use Cargo's debug executable when `YARRRML_TRANSLATOR_BIN` is unset. See [VERIFICATION.md](VERIFICATION.md) for the observed results, scope, and implementation limitations.
