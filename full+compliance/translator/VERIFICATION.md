# Verification report

The crate-backed release executable built offline with stable Rust 1.100.1. Eight original tests passed. The release executable also ran on 467 completed fixtures. Of 412 positive fixtures, 378 matched the supplied RDF graph exactly. The other 34 matched after removing inferable RML types and redundant default `rml:termType` triples from both graphs. All 55 negative fixtures produced their documented error, a nonzero exit status, and empty stdout. These counts match the original implementation.

## Completed fixture results

The table uses strict RDF graph isomorphism, before any RML inference normalization. Passed positive cases also met the fixture's warning expectation.

| Suite | Positive passed | Positive failed | Positive unverified | Negative passed | Negative failed | Negative unverified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| base-iri | 18 | 5 | 0 | 4 | 0 | 0 |
| conditions | 10 | 0 | 0 | 1 | 0 | 0 |
| conformance-and-errors | 3 | 0 | 0 | 2 | 0 | 0 |
| data-sources | 55 | 0 | 0 | 26 | 0 | 0 |
| expressions | 17 | 0 | 0 | 0 | 0 | 0 |
| extensions | 14 | 0 | 0 | 0 | 0 | 0 |
| functions | 13 | 0 | 0 | 0 | 0 | 0 |
| mappings | 103 | 2 | 0 | 17 | 0 | 0 |
| prefixes-and-namespaces | 12 | 0 | 0 | 2 | 0 | 0 |
| shortcuts | 27 | 0 | 0 | 0 | 0 | 0 |
| spec-examples | 55 | 27 | 0 | 0 | 0 | 0 |
| targets | 51 | 0 | 0 | 3 | 0 | 0 |
| **Total** | **378** | **34** | **0** | **55** | **0** | **0** |

### Strict graph failures

- **base-iri**. `BASE-010`, `BASE-020`, `BASE-021`, `BASE-022`, `BASE-024`.
- **mappings**. `GRAPH-018`, `SUBJ-002`.
- **spec-examples**. `base-inverse`, `csv-keys`, `ds1`, `ds1-sc`, `ds3`, `ds4`, `ds5`, `logical-views`, `logical-views-annotations`, `logical-views-index`, `otc`, `oto`, `otts`, `ref-map`, `ref-map-inverse`, `ref-map-list`, `ref-map-natural`, `ref-map-sources`, `singletarget`, `sparql-target`, `st-shortcut`, `t`, `target-encoding-mode`, `ts`, `tt`, `tts`, `views-fields`.

The base and mapping differences are explicit IRI term types for maps where RML supplies the IRI default. The completed examples differ in explicit types for logical sources, logical views, logical targets, referencing object maps, or source access descriptions. The compliance index describes normalization of such triples. The secondary comparison removed only those contextually inferable assertions and then compared the remaining graphs by isomorphism. The strict comparison kept every triple. [Compliance verification conventions](../yarrrml-compliance/README.md)

### Original specification examples

The 82 original snippets under `spec-examples/*/spec/` were invoked separately. Eleven matched their original reference exactly. Seventy-one differed under standalone strict comparison, which includes early errors on some fragments. These original snippets are reference material excluded from the completed-suite counts. Their references can use unexpanded RML shortcuts or rely on example-only input, source, namespace, or completion context. The harness prints each original result that differs and its reason. The fixture tree contained 82 completed examples, even though the summary prose in the index gives 80. [Spec examples](../spec-examples/README.md) · [Example index](../spec-examples/examples.md)

## Comparison method

- The harness recursively discovered the case directories under the supplied suites, used their `README.md` expectations, and invoked the binary on each `mapping.yml`. Negative checks matched diagnostics to the case documentation.
- `oxttl` parsed both graphs using the same fallback document base for relative IRIs. OxRDF compared the parsed graphs by RDFC-1.0 canonicalization with SHA-256, preserving IRIs, literal text, and datatypes while canonicalizing blank node labels.
- No `output.nq` or source data was used for comparison. Rule execution and processor interoperability were outside this verification. Full YAML 1.2 compatibility and the graph vocabularies chosen for extension features without supplied translation rules remain unverified. [Implementation limitations](README.md)

## Commands run

Build and test commands from `translator/`:

```sh
rustc --version
CARGO_NET_OFFLINE=false cargo fetch
CARGO_NET_OFFLINE=true cargo fmt --all
CARGO_NET_OFFLINE=true cargo test --offline --locked
CARGO_NET_OFFLINE=true cargo build --release --offline --locked
CARGO_NET_OFFLINE=true cargo test --offline --test fixtures verify_supplied_cases -- --ignored --nocapture
CARGO_NET_OFFLINE=true cargo test --release --offline --locked --test fixtures verify_supplied_cases -- --ignored --nocapture
CARGO_NET_OFFLINE=true YARRRML_STRICT_GRAPHS=1 cargo test --release --offline --locked --test fixtures verify_supplied_cases -- --ignored --nocapture
```

The strict-only assertion returned exit status 101 for the 34 reported graph differences. From `/private/tmp`, I also invoked the absolute path to the release binary with the completed `overview/mapping.yml`, the negative `CONF-002/mapping.yml`, and the absent path `/private/tmp/yarrrml-fixture-does-not-exist.yml`. The exit statuses were 0, 1, and 1. Both errors wrote zero stdout bytes.

## Supplied files read

All 21 requested reference files were opened. No requested file was inaccessible.

- `yarrrml-full.html`
- `yarrrml.schema.yml`
- `rml-modules/RML Logical Views.html`
- `rml-modules/RML-CC_ Collections and Containers in RML.html`
- `rml-modules/RML-Core.html`
- `rml-modules/RML-FNML.html`
- `rml-modules/RML-IO.html`
- `spec-examples/README.md`
- `spec-examples/examples.md`
- `yarrrml-compliance/README.md`
- `yarrrml-compliance/base-iri/README.md`
- `yarrrml-compliance/conditions/README.md`
- `yarrrml-compliance/conformance-and-errors/README.md`
- `yarrrml-compliance/data-sources/README.md`
- `yarrrml-compliance/expressions/README.md`
- `yarrrml-compliance/extensions/README.md`
- `yarrrml-compliance/functions/README.md`
- `yarrrml-compliance/mappings/README.md`
- `yarrrml-compliance/prefixes-and-namespaces/README.md`
- `yarrrml-compliance/shortcuts/README.md`
- `yarrrml-compliance/targets/README.md`

The initial directory check found no existing `translator/`. The first implementation and test code were written with the original isolation restrictions. The follow-up explicitly authorized general-purpose YAML and RDF crates, so Cargo fetched the required packages from crates.io and then built and tested offline with the updated lockfile. No YARRRML translator dependency was used. The supplied materials were left unchanged.
