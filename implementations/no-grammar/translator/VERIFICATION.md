# Verification report

## Results

The offline release build produced `target/release/yarrrml-translator` on stable Rust 1.100.1 (aarch64-apple-darwin). The release executable produced an isomorphic RML graph for every completed positive fixture and emitted no warnings on those inputs.

| Supplied suite | Positive passed | Positive failed | Positive unverified | Negative passed | Negative failed | Negative unverified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `spec-examples`, completed fixtures | 82 | 0 | 0 | 0 | 0 | 0 |

There are no documented negative fixtures in the supplied suite and no failing completed case identifiers. The index and recursively enumerated directories agree on 82 completed cases. The suite README's execution-summary totals describe 80 cases. The verification counts use the 82 indexed case directories and their per-case instructions.

The fixture test invoked the command from the suite directory using an absolute input path. It parsed the emitted Turtle and the corresponding `mapping.ttl` using each case's stated base IRI, then compared canonical RDF graphs. The comparison preserves IRIs, lexical forms, datatypes, language tags, and RDF list structure. It ignores blank-node labels, triple order, and prefix spelling. The fixture runner checks the documented exit and warning expectations. The fixtures' execution output was outside the comparison.

Nine original Rust tests passed. They cover lexical forms, expression and prefix escaping, typed and language-tagged constants, warnings, native Turtle parsing, and combinations of views, collections, functions, joins, targets, inverse rules, and source numbering. The negative test exercises 36 invalid documents and checks their diagnostic text. The CLI test also checks an unreadable input and rejection after an earlier valid rule, with empty stdout in both cases.

## Original excerpt audit

The 82 `spec/` copies are excerpts of the same examples and contribute no additional cases to the totals above. The release executable was also run directly on each excerpt, with its adjacent Turtle used for a raw graph comparison.

| Supplementary comparison | Positive equivalent | Raw graph mismatches | Unverified input | Negative cases |
| --- | ---: | ---: | ---: | ---: |
| `spec-examples/*/spec`, original excerpts | 29 | 52 | 1 | 0 |

All 46 warnings explicitly documented for original excerpts appeared. The 52 raw graph mismatches are listed below. The supplied excerpts use compact RML properties, elide declarations or implicit sources, and sometimes choose a different RML representation, such as a subject class shortcut. Their raw graphs are non-isomorphic. Semantic equivalence after accounting for those document contexts and graph rewrites was not verified. The remaining excerpt, `mappings`, uses the literal placeholder `...` for both mapping bodies and is rejected as a standalone input.

- `base-inverse`, `collections`, `collections-long`, `cond`, `cond-object`, `cond-several`, `cond2`, `custom-prefixes`
- `datatype`, `datatype-map`, `datatype-sc`, `datatype2`, `datatype2-sc`, `fn`, `fn-datatype`, `fn-recursive`, `fn-return`, `fn-return-sc`, `fn-sc`
- `graphs-blank`, `graphs-data`, `graphs-default`, `graphs-null`, `graphs-po`, `graphs-s`, `graphs-several`
- `lang`, `lang-map`, `lang-sc`, `lang2`, `lang2-sc`, `logical-views`, `logical-views-index`
- `mapping-without-source`, `override-prefix`, `overview`, `po`, `po-inverse`, `po-sc`, `po-types`, `po2`, `po2-sc`, `po3`, `po3-sc`
- `ref-map`, `ref-map-inverse`, `ref-map-list`, `ref-map-natural`, `ref-map-sources`, `subject-fn`, `views-fields`, `wot`

## References read and isolation

All eight requested paths opened successfully.

- `yarrrml-without-grammar.html`
- `rml-modules/RML Logical Views.html`
- `rml-modules/RML-CC_ Collections and Containers in RML.html`
- `rml-modules/RML-Core.html`
- `rml-modules/RML-FNML.html`
- `rml-modules/RML-IO.html`
- `spec-examples/README.md`
- `spec-examples/examples.md`

The run also read all 82 per-case READMEs and both versions of each `mapping.yml` and `mapping.ttl`. No local machine-readable YARRRML schema was found in the supplied materials. Translation and validation were implemented from the local documents. No prior implementation, history, agent, or external reference was used. Cargo used the local dependency cache in offline mode. No isolation issue was observed. The supplied materials were left unchanged.

## Interpretation decisions and verification limits

- Section 11.1 prohibits multiple spellings of a key in one YAML mapping, while section 12 describes a warning with the last spelling winning. The translator follows the diagnostic behavior described by section 12 and rejects repeated identical YAML keys.
- Expanded RML map properties are used consistently, including for constant predicates, language and datatype maps, function names, parameters, and returns. Where the YARRRML algorithm specifies several simultaneous conditions, the translator emits each condition as described there. The supplied FNML draft describes a single condition property in its cardinality text.
- The Core generation rule concatenates the mapping base with relative generated IRIs and gives `http://example.org/` as its default. This is separate from RFC resolution of rule identifiers against `ruleBase`. Inverse rules for mapping references preserve constant graph and predicate IRIs from the original mapping when the parent mapping has a different base.
- If a predicate group mixes `rdf:type` with other predicates, it is split by predicate role so that each group gets its own default object term type. A list of parent mappings expands in order before inverse-rule numbering.
- Core returns a constant RDF term directly. Static language and datatype overrides are folded into that constant. A data-dependent override on a constant lexical value uses a function-valued expression with FNML's `IF` to carry the lexical value while retaining the override map.
- The local texts give limited RDF serialization detail for remote file access, SPARQL sources, CSS3 and SPARQL CSV reference formulations, and WoT API-key security. The translator uses DCAT distribution download IRIs for remote files, SPARQL Service Description for endpoints, `rml:CSS3` and `rml:SPARQLCSV` for the extra formulations, and the supplied WoT namespaces for security. The fixture suite has a WoT no-security source and a SPARQL target, with no reference graphs for those other extension encodings.
- A view used recursively as an input or join parent is rejected. Structural annotations may refer back to the same or another declared view without causing recursive generation. RML-CC requires a nonempty list of member maps. An explicitly empty YARRRML gather is serialized with a warning about that RML-CC constraint.
- The translator checks document structure and the declared subset of YAML 1.2 Core, including exact scalar lexical forms. Local tags outside the Core types, recursive aliases, documents nested beyond the parser limit, and YAML streams containing more than one document are unsupported.
- Execution behavior of sources, targets, queries, data formats, and functions was outside the translation verification. Data-dependent validity, including whether custom functions return the types their callers expect, remains the executing processor's responsibility.

## Direct dependencies

| Crate | Resolved version | Purpose |
| --- | --- | --- |
| `yaml-rust2` | 0.13.2 | YAML parse events, quoting styles, and scalar spellings |
| `regex` | 1.13.2 | YAML Core scalar classification and author shorthand parsing |
| `oxiri` | 0.2.11 | IRI validation and rule-base resolution |
| `oxilangtag` | 0.1.6 | Validation of language tags folded into RDF constants |
| `oxttl` | 0.2.6 | Turtle parsing in tests |
| `oxrdf` | 0.2.4 | RDF graph representation for the canonicalizer in tests |
| `rdf-canon` | 0.15.3 | RDF graph canonicalization in tests |

## Cargo commands run

Cargo resolution and builds ran with `CARGO_NET_OFFLINE=true`. These commands were run from `translator/`. The last release fixture run used the release executable for both versions of every example.

```sh
export CARGO_NET_OFFLINE=true
cargo check --offline
cargo fmt --all
cargo test --offline --test fixtures -- --nocapture
cargo test --offline
cargo clippy --offline --all-targets -- -D warnings
cargo fmt --all -- --check
cargo build --release --offline
YARRRML_TEST_BINARY="$PWD/target/release/yarrrml-translator" \
  cargo test --offline --test fixtures -- --nocapture
```

The first fixture run exposed an offset when extracting the predefined prefix table. Fixing the table restored all 41 initially mismatched completed cases. The strict Clippy run initially reported nested conditions that could be collapsed. The corrected project passed the final format, lint, test, and release checks.
