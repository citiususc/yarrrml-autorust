# YARRRML to RML translator

This Rust CLI translates one YARRRML document into a UTF-8 Turtle mapping graph. It uses `yaml-rust2` for YAML parsing, `oxrdf` for RDF terms and graphs, and `oxttl` for Turtle I/O. The YARRRML-to-RML rules are implemented here.

## Build and run offline

From this directory, using a stable Rust toolchain with Cargo and the dependencies in `Cargo.lock` already cached:

```sh
export CARGO_NET_OFFLINE=true
cargo build --release --offline --locked
./target/release/yarrrml-translator path/to/input.yml > output.ttl
```

On a fresh machine, run `cargo fetch --locked` once with network access before building offline.

The executable accepts one input path. You can invoke it from any working directory. Successful translations write only the graph to stdout and send warnings to stderr. Translation errors and input read errors produce a nonzero exit status, a diagnostic on stderr, and empty stdout. The translator describes sources and targets without opening them. RML processors resolve `rml:MappingDirectory` relative to the mapping they execute, so keep the exported mapping beside its YARRRML input when you want the same mapping-directory-relative paths.

## Test offline

```sh
export CARGO_NET_OFFLINE=true
cargo test --offline --locked
cargo test --release --offline --locked --test fixtures verify_supplied_cases -- --ignored --nocapture
```

The second command requires the supplied `spec-examples/` and `yarrrml-compliance/` directories beside this Cargo project. The harness checks the CLI's exit status, diagnostics, and stdout. It reads the mapping graphs with `oxttl` and compares them using OxRDF's RDFC-1.0 canonicalization. It reports exact graph differences and checks whether the documented RML types and defaults account for them. Set `YARRRML_STRICT_GRAPHS=1` for the same command to require exact isomorphism as an assertion. See [VERIFICATION.md](VERIFICATION.md) for the recorded results.

## Interpretation and limitations

- The translator emits expanded mapping properties and assigns rule IRIs independently of the mapping data base IRI. Constant relative IRIs in IRI term positions use the effective RML base and RML’s string-concatenation rule. Relative references and templates retain their lexical form for the RML processor.
- A predicate-object combination that mixes `rdf:type` with other predicates may produce two predicate-object maps so that the object defaults apply to each group. A join without a condition is translated as specified, even if an RML processor may reject it because the logical sources differ.
- The grammar requires unique YAML keys and treats a long key plus its alias as nonconforming. The translator follows the document's processor guidance for that alias case and unknown keys by using the last spelling and warning, or ignoring the unknown key and warning. Repeated identical keys are rejected.
- The YAML adapter accepts a single document with string keys and preserves scalar spelling and mapping order. It supports aliases to previously completed nodes, limits nesting and alias expansion, and rejects custom tags and cyclic aliases. Full YAML 1.2 feature coverage beyond the supplied cases has not been verified.
- Numeric scalars keep their spelling where the XSD datatype accepts it. YAML infinities and NaN use the specified XSD spelling. Hexadecimal and octal integers are rendered as decimal for the XSD integer lexical space.
- The extension text gives no complete mapping-graph encoding for remote-file access, source SPARQL endpoints, extension reference formulations, or WoT API-key security. The translator uses an RML source with its URL for remote files, Service Description vocabulary for SPARQL sources, RML namespace identifiers for CSS3 and SPARQL CSV, and the documented WoT scheme with the supplied fields for API keys. Processor interoperability for these choices is unverified. Independently specified request, dynamic-target, and incremental mapping extensions are outside the supplied definitions.
- When a short source sequence begins with `path~form`, an unrecognized second string is interpreted as the iterator. A recognized second source name makes it a sequence of sources. Nesting source shortcuts disambiguates multi-source input.
