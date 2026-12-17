# Verification report

## Results

| Suite | Positive passed | Positive failed | Positive unverified | Negative passed | Negative failed | Negative unverified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Supplied completed `spec-examples` | 82 | 0 | 0 | 0 | 0 | 0 |
| Original translator checks | 7 | 0 | 0 | 29 | 0 | 0 |

The original negative checks cover 25 invalid documents and four CLI failure invocations. Each assertion passed, including the assertion that a later translation error leaves stdout empty after the translator has processed an earlier valid rule. The graph comparison also has a separate self-test for blank-node identity, prefix expansion, literal lexical forms, and datatype sensitivity. Cargo reported 12 passing test functions overall.

There were no failing fixture identifiers. The supplied README's summary says 80 cases. The index and recursive enumeration each yielded 82 completed cases. All 82 case READMEs expect success without warnings. Each case had an original `spec/mapping.yml` and a completed `mapping.yml`. Original snippets were read as reference material and contributed zero additional suite cases. All 82 completed cases supplied `mapping.ttl`. No `output.nq` file was used as a translation reference.

The offline release executable produced UTF-8 Turtle for each case. The verifier parses both graphs, expands prefix declarations and resolves relative IRI references, and treats blank-node property lists and RDF collections as triples. OxTTL parses the Turtle. OxRDF applies RDFC-1.0 canonicalization with SHA-256 and compares the resulting graphs. The comparison preserves RDF term identity, including literal lexical values and datatypes. It uses a common virtual Turtle document base for relative graph IRIs. The case README's default base applies to rule execution, which the translator does not perform.

## Required inputs opened

- `yarrrml-full.html`
- `yarrrml.schema.yml`
- `rml-modules/RML Logical Views.html`
- `rml-modules/RML-CC_ Collections and Containers in RML.html`
- `rml-modules/RML-Core.html`
- `rml-modules/RML-FNML.html`
- `rml-modules/RML-IO.html`
- `spec-examples/README.md`
- `spec-examples/examples.md`

All listed files opened. The suite verification also read the completed case instructions, inputs, and reference graphs. No supplied material was changed. The in-progress project was moved at the user's direction to the sibling `full-implementation` directory. The continuation used a temporary copy of that same project for editing and published it to the designated directory. The initial implementation used no dependencies. During the crate replacement, Cargo fetched the requested packages from crates.io. The YARRRML translation rules continue to use the supplied local specifications. The replacement and verification did not change the supplied materials.

## Interpretation and limitations

- `yaml-rust2` handles YAML syntax. The YARRRML adapter requires string mapping keys, rejects duplicate keys and recursive aliases, and resolves Core scalar types while preserving original numeric spellings. Non-Core YAML types are outside the YARRRML input schema. The fixture run is not an exhaustive YAML conformance test.
- YARRRML describes several conditions on a term and blank graph names, even though portions of the supplied RML-FNML and RML-Core texts describe narrower cardinality or term types. The translator follows the YARRRML rules and their reference graphs on both constructs. It does not assess processor-specific runtime support.
- The supplied schema omits source `namespaces` even though the YARRRML prose defines it. The translator implements the prose, including the XPath-only restriction. The prose also describes warning and taking the last equivalent spelling of a key. The translator follows that recovery for distinct shorthand keys and rejects exact duplicate YAML keys.
- Where a predicate list contains both `rdf:type` and other predicates, the translator emits separate predicate-object maps so each predicate receives its own object term-type default. For inverse generation, the ordinary object rules apply to the mixed combination. The fixtures do not give a graph for this combination.
- Where a literal constant has a static datatype or language, the translator also encodes it in the RDF constant because RML-Core returns the constant RDF term directly. For a dynamic annotation on a fixed value, it emits a fixed template so the annotation can participate in term generation. There is no supplied fixture for the dynamic constant case.
- Remote file and SPARQL source access, non-core reference formulations, and WoT API-key security are implemented from the supplied descriptions. Their exact RDF encodings outside the supplied examples have no independent fixture comparison. Remote files without a CSVW dialect use their access IRI as the source resource.
- HTTP Request Access, Dynamic Targets, and IncRML have separate specifications referenced by link only. Those links were not followed under the isolation rules, and those extensions are outside the verified implementation.
- The run verifies translation graphs. It did not verify execution outputs or contact any described source or target.

## Commands run

Stable toolchain versions reported `rustc 1.100.1` and `cargo 1.100.1`. Cargo fetched the dependencies before the offline build and verification:

```sh
cargo fetch
CARGO_NET_OFFLINE=true cargo fmt --all
CARGO_NET_OFFLINE=true cargo build --release --offline --locked
CARGO_NET_OFFLINE=true cargo test --offline --locked
YARRRML_SPEC_EXAMPLES="$(cd ../../spec-examples && pwd)" \
YARRRML_TRANSLATOR_BIN="$PWD/target/release/yarrrml-translator" \
CARGO_NET_OFFLINE=true cargo test --offline --locked -- --nocapture
CARGO_NET_OFFLINE=true cargo clippy --offline --locked --all-targets -- -D warnings
```
