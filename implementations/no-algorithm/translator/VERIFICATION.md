# Verification report

## Results

Verified with stable Rust 1.100.1, Cargo 1.100.1, and the dependencies in `Cargo.lock`. The release build produced `target/release/yarrrml-translator`.

| Suite | Positive passed | Positive failed | Positive unverified | Negative passed | Negative failed | Negative unverified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Supplied `spec-examples`, completed fixtures | 82 | 0 | 0 | 0 | 0 | 0 |
| Handwritten Rust integration tests, counted by test function | 8 | 0 | 0 | 2 | 0 | 0 |

The supplied suite contains 82 completed fixtures with Turtle references and no documented negative cases. The fixture test ran the executable from a temporary working directory and compared each graph to that fixture's `mapping.ttl`. It resolved relative IRIs using the case's documented base IRI, parsed both graphs with oxttl, canonicalized blank nodes with oxrdf, and compared the resulting RDF graphs. The comparison preserves IRIs, literal lexical forms, language tags, and datatypes under RDF term equality. It also checked the expected successful exit and absence of warnings.

The 82 `spec/mapping.yml` files are original snippets corresponding to the completed fixtures. They were read as reference material and excluded from the fixture totals. Some are partial documents or use undeclared prefixes supplied by the spec's example context. There are no failing completed case identifiers.

The handwritten negative tests cover malformed YAML and YARRRML, missing names, graph and rule constraints, a missing input file, and invalid argument counts. The handwritten positive tests exercise lexical preservation, bases, escaping, hosts and sources described in the graph, Web of Things numbering, views and annotations, functions, joins, collections, warnings, and valid Turtle parsing.

## Commands run

```sh
export CARGO_NET_OFFLINE=true
cargo check --offline
cargo fmt --all
cargo fmt --all -- --check
cargo clippy --offline --all-targets -- -D warnings
cargo test --offline --test translation
cargo test --offline -- --nocapture
cargo test --offline --locked -- --nocapture
cargo build --release --offline
cargo build --release --offline --locked
test -x target/release/yarrrml-translator
YARRRML_TEST_BIN="$PWD/target/release/yarrrml-translator" \
  cargo test --offline --test fixtures -- --nocapture
```

During development, the isolated fixture test was also run with the debug executable. Intermediate runs caught compiler and lint errors and a handwritten test that needed long-form `value` because `~alice` at the end of a short term is parsed as a suffix. The final runs supersede those results.

## References read

| File | Status |
| --- | --- |
| `yarrrml-spec.html` | Read |
| `yarrrml.schema.yml` | Read |
| `rml-modules/RML Logical Views.html` | Read |
| `rml-modules/RML-CC_ Collections and Containers in RML.html` | Read |
| `rml-modules/RML-Core.html` | Read |
| `rml-modules/RML-FNML.html` | Read |
| `rml-modules/RML-IO.html` | Read |
| `spec-examples/README.md` | Read |
| `spec-examples/examples.md` | Read |

All required files opened. The suite was enumerated recursively. Each completed case's instructions and `mapping.yml` were read and its `mapping.ttl` was used for comparison. No isolation issue was encountered. The references and fixtures were left unchanged. Only the supplied references, their test fixtures, and permitted installed tools and dependencies were used. Verification performed no mapping execution and used no data source, target, executed-output fixture, or external resource.

## Direct dependencies

| Crate | Version | Purpose |
| --- | --- | --- |
| `yaml-rust2` | 0.13.2 | Offline YAML syntax parsing through events, preserving scalar spelling for YAML 1.2 core numeric literals |
| `oxiri` | 0.2.11 | IRI and IRI-reference validation and resolution of generated rule identifiers |
| `oxilangtag` | 0.1.6 | Validation of static RDF language tags |
| `oxttl` | 0.2.6 | Turtle parsing in verification tests |
| `oxrdf` | 0.3.6 | RDF graphs, blank-node canonicalization, and graph equality in verification tests |

## Reference discrepancies and implementation decisions

- YARRRML §11.1 and §13.1 prohibit using several aliases of the same key. The informative §12 describes warning and taking the last value. The translator rejects conflicting aliases. It warns and ignores unknown keys as described in §12, even though the structural schema closes those mappings.
- YARRRML §10 specifies several `rml:condition` triples when all conditions must hold. The RML-FNML module states a maximum of one per expression map. Translation follows the explicit YARRRML rule and the `cond-several` reference. Execution by an RML processor that enforces the module's cardinality was unverified.
- The completed suite expands RML shortcuts such as `rml:predicate` and uses explicit predicate-object maps for type triples. The translator emits that graph form. A static datatype or language on a constant literal is encoded in the RDF literal itself because RML-Core defines the constant as the generated term. A dynamic modifier on a constant uses a reference-free template, or FNML `IF` with a constant result for an empty string. These forms were checked at translation level.
- Relative term IRIs use RML-Core's base concatenation rule, with its documented default of `http://example.org/`. The generated rule IRIs follow the separate YARRRML fragment rule. Unused named sources, targets, and views are retained in the mapping graph.
- A bare string used directly as a mapping source or term target denotes a named definition unless it has an access suffix. Use a sequence or a long-form map for inline unsuffixed access. For `viewOn`, a declared name takes priority over an inline file path with an inferable extension. YAML aliases are expanded. The parser rejects recursive aliases and limits YAML nesting to 128 levels.
- The supplied materials give the syntax of remote files, the CSS3 and SPARQL CSV reference formulations, and WoT API-key security, with incomplete RDF vocabulary guidance for those variants. The implementation uses DCAT distributions for remote files, `rml:CSS3` and `rml:SPARQLCSV` for the extra formulations, and WoT security properties plus `rml:value` for the API-key value. These choices and serialization IRIs outside the fixtures have no graph-equivalence evidence in the supplied suite.
- Appendix A.6 names separate specifications for HTTP request access, dynamic targets, and IncRML/LDES. Their mapping rules were unavailable under isolation. Those extensions remain unimplemented, including references in shortcut access locations. The translator does not validate query dialects, verify data-dependent constraints, or execute functions and mappings. RML execution, interoperability, and full conformance beyond the translation tests remain unverified.
