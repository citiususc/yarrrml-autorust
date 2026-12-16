# Why the RML coverage cases fail

The four translators completed **1,040 implementation–case evaluations**. The baseline recorded **781 passes after normalization, 252 graph mismatches, and 7 translation errors**. Three graph mismatches also produced warnings the fixture did not expect. All four translators built successfully. Every reference mapping and every generated mapping from a successful translation parsed as Turtle.

## Results by module

| Module | Cases per implementation | `full` | `full+compliance` | `no-algorithm` | `no-grammar` |
| --- | ---: | ---: | ---: | ---: | ---: |
| `rml-cc` | 28 | 4 | 11 | 4 | 4 |
| `rml-core` | 62 | 57 | 61 | 59 | 59 |
| `rml-fnml` | 17 | 2 | 2 | 2 | 2 |
| `rml-io` | 65 | 42 | 42 | 42 | 42 |
| `rml-io-registry` | 58 | 58 | 58 | 58 | 58 |
| `rml-lv` | 30 | 30 | 30 | 24 | 30 |
| **Total passed** | **260** | **193** | **204** | **189** | **195** |

The baseline includes the [module summary](rml-coverage-results/20261216-130033-674206/summary.csv), [all case verdicts](rml-coverage-results/20261216-130033-674206/cases.csv), generated Turtle and stderr. The [failure index](failure-details.csv) identifies the cause and evidence paths for every failed pair. Clean builds from a separate copy reproduced all 1,040 verdicts.

## How the differences were verified

The runner parses generated and expected Turtle with the same fixture-specific base IRI and compares the RDF graphs using RDFC-1.0 canonicalization. Its normalization expands constant shortcuts and `rml:class`, removes redundant class assertions where the mapping structure implies them, and reconciles ordinary term-type defaults. All baseline passes required this normalization.

During diagnosis, a targeted edit for each graph mismatch made the two already-normalized graphs isomorphic. For the translation errors, the input, stderr and corresponding Rust parser branch identify the rejection. These diagnostic edits were applied in memory during the analysis. The saved verdicts and artifacts reflect the original run.

The benchmark measures agreement with the bundled mapping graphs. It does not execute the generated mappings against the input data or compare their `output.nq` files. A graph mismatch can reflect a missing explicit assertion, a different vocabulary term or a meaningful change in the generated mapping. Counts below are implementation–case pairs.

## RML-CC collections and containers · 89 mismatches

- **68 omitted blank-node head types.** Each translator omits `rml:termType rml:BlankNode` in 17 cases. For example, the expected graph declares a blank-node head for the anonymous `rdf:Alt` in `RMLTC-CC-0001-Alt`. The output contains `rml:gather` and `rml:gatherAs` but omits the explicit head type. RML-CC describes the anonymous head as a new blank node when the gather map supplies no naming expression. The comparator preserves gather-head types. [Fixture](rml-coverage/rml-cc/RMLTC-CC-0001-Alt/mapping.ttl) · [Generated mapping](rml-coverage-results/20261216-130033-674206/full/rml-cc/RMLTC-CC-0001-Alt/actual.ttl) · [RML-CC §6.2](<full/rml-modules/RML-CC_ Collections and Containers in RML.html#named>)
- **21 omitted IRI head types.** `full`, `no-algorithm` and `no-grammar` each omit `rml:termType rml:IRI` in seven cases. `RMLTC-CC-0002-Bag`, for example, supplies a head template and `type: iri`. The three generators emit the template and gather structure without the explicit type. `full+compliance` includes the IRI type in these seven cases. [Fixture](rml-coverage/rml-cc/RMLTC-CC-0002-Bag/mapping.yml) · [Generated mapping](rml-coverage-results/20261216-130033-674206/full/rml-cc/RMLTC-CC-0002-Bag/actual.ttl) · [Compliance mapping](rml-coverage-results/20261216-130033-674206/full+compliance/rml-cc/RMLTC-CC-0002-Bag/actual.ttl)

## RML-IO sources and targets · 92 mismatches

- **88 omitted target class assertions.** In 22 cases per translator, the expected file-access node carries both `rdf:type rml:FilePath` and `rdf:type rml:Target`. The generated node retains `rml:FilePath`; the other type is missing. In each mismatch, restoring the missing target class assertion or assertions accounts for the complete graph difference. RML-IO describes `rml:FilePath` as a subclass of `rml:Target` in this context. The comparator uses RDF graph isomorphism without RDFS entailment. [Fixture](rml-coverage/rml-io/RMLTTC0004a/mapping.ttl) · [Generated mapping](rml-coverage-results/20261216-130033-674206/full/rml-io/RMLTTC0004a/actual.ttl) · [RML-IO target vocabulary](full/rml-modules/RML-IO.html#logical-target-vocabulary)
- **4 SPARQL CSV vocabulary mismatches.** For `RMLSTC0003`, all four translators map `referenceFormulation: sparqlcsv` to `http://w3id.org/rml/SPARQLCSV`. The reference graph uses `http://www.w3.org/ns/formats/SPARQL_Results_CSV`. The query and the rest of the normalized mapping match. [Fixture](rml-coverage/rml-io/RMLSTC0003/mapping.ttl) · [Generated mapping](rml-coverage-results/20261216-130033-674206/full/rml-io/RMLSTC0003/actual.ttl)
- **3 additional warning mismatches.** `RMLTTC0005b` requests UTF-16 for N-Quads and declares that it expects no warning. `full`, `full+compliance` and `no-algorithm` warn about this combination. N-Quads specifies UTF-8. The three warning mismatches are already included in the 88 target-type mismatches. [Fixture](rml-coverage/rml-io/RMLTTC0005b/README.md) · [Example stderr](rml-coverage-results/20261216-130033-674206/full/rml-io/RMLTTC0005b/stderr.log) · [N-Quads specification](https://www.w3.org/TR/n-quads/#sec-mediaReg)

## RML-FNML functions · 59 mismatches and 1 translation error

- **56 omitted literal input types.** Fourteen cases in each translator omit `rml:termType rml:Literal` on a function's nested `rml:inputValueMap`. The expected and generated parameter bindings and input expressions otherwise agree. The runner's term-type normalization covers ordinary subject, predicate, object and graph maps. It keeps explicit input-map types in the comparison. [Fixture](rml-coverage/rml-fnml/RMLFNMLTC0002-CSV/mapping.ttl) · [Generated mapping](rml-coverage-results/20261216-130033-674206/full/rml-fnml/RMLFNMLTC0002-CSV/actual.ttl) · [RML-FNML input map](full/rml-modules/RML-FNML.html#input-value-mapping-rml-inputvaluemap)
- **3 omitted IRI input types.** `RMLFNMLTC0005-CSV` explicitly requests an IRI for the function input with template `Name: {Name}`. The three successful translations emit that template and omit `rml:termType rml:IRI`. The missing assertion concerns the argument term passed to the function. Runtime behaviour was outside this evaluation. [Fixture](rml-coverage/rml-fnml/RMLFNMLTC0005-CSV/mapping.ttl) · [Generated mapping](rml-coverage-results/20261216-130033-674206/full/rml-fnml/RMLFNMLTC0005-CSV/actual.ttl)
- **1 nested parameter rejected by `no-grammar`.** In the same fixture, the outer function name is present. The parameter value is itself a term map with a nested `value` and `type: iri`. The parser passes the nested mapping to its generic expression handler, whose mapping branch requires a function key. The diagnostic is `missing function`, and the CLI emits no Turtle. [Input](rml-coverage/rml-fnml/RMLFNMLTC0005-CSV/mapping.yml) · [Parameter parsing](no-grammar/translator/src/term.rs#L637-L670) · [Expression parsing](no-grammar/translator/src/term.rs#L127-L135) · [stderr](rml-coverage-results/20261216-130033-674206/no-grammar/rml-fnml/RMLFNMLTC0005-CSV/stderr.log)

## RML Core literals · 12 mismatches

- **8 constant-language representation differences.** In `RMLTC0032a` and `RMLTC0032d`, the references use plain `"Gaston Lagaffe"` plus a constant language map. `full` tags the constant and retains the language map. `no-algorithm` and `no-grammar` emit only the tagged constant. In `RMLTC0028c-JSON`, the reference instead uses `"train"@en` directly. `full` emits the tagged value with an extra language map, while `full+compliance` emits a plain value plus a language map. These reference encodings differ across fixtures, and the runner keeps them distinct. [Gaston fixture](rml-coverage/rml-core/RMLTC0032a/mapping.ttl) · [Train fixture](rml-coverage/rml-core/RMLTC0028c-JSON/mapping.ttl)
- **3 extra types on dynamic language maps.** `full`, `no-algorithm` and `no-grammar` add `rml:termType rml:Literal` to the nested language map in `RMLTC0031c-JSON`. The reference language map contains only the language-tag template. The difference is on the nested map, rather than the enclosing object map. [Fixture](rml-coverage/rml-core/RMLTC0031c-JSON/mapping.ttl) · [Generated mapping](rml-coverage-results/20261216-130033-674206/full/rml-core/RMLTC0031c-JSON/actual.ttl)
- **1 extra datatype map on a typed constant.** In `RMLTC0028a-JSON`, `full` emits the expected boolean constant, along with a separate datatype map pointing to `xsd:boolean`. Removing that extra datatype map accounts for the full graph difference. [Fixture](rml-coverage/rml-core/RMLTC0028a-JSON/mapping.ttl) · [Generated mapping](rml-coverage-results/20261216-130033-674206/full/rml-core/RMLTC0028a-JSON/actual.ttl)

## RML Logical Views · 6 translation errors

`no-algorithm` rejects the bare root index in `$(#)`. Its scope check strips a trailing `.#` for field-qualified indices and then looks up the remaining string in the declared field set. A bare `#` has no such suffix and fails the lookup. RML-LV defines `#` as an implicit, referenceable root index. The affected cases are `RMLLVTC0003a`, `RMLLVTC0004a`, `RMLLVTC0006f`, `RMLLVTC0007a`, `RMLLVTC0007b` and `RMLLVTC0007c`. [Scope check](no-algorithm/translator/src/term.rs#L129-L135) · [Example input](rml-coverage/rml-lv/RMLLVTC0003a/mapping.yml) · [Example stderr](rml-coverage-results/20261216-130033-674206/no-algorithm/rml-lv/RMLLVTC0003a/stderr.log) · [RML-LV iterator definition](<full/rml-modules/RML Logical Views.html#logical-view-iterator>)

## RML-IO Registry · 0 failures

Every translator passed all 58 registry cases under the benchmark's normalization.
