# RML coverage failure report

[Reproduce the results](../README.md#reproduce-the-results) · [Failure index](failure-details.csv)

The four translators completed **1,040 implementation–case evaluations**. The baseline recorded **1,025 graph matches after normalization, 8 graph mismatches and 7 translation errors**. Three graph matches also produced an unexpected warning, bringing the totals to **1,022 passes and 18 failures**. All four translators built successfully. Every reference mapping and every generated mapping from a successful translation parsed as Turtle.

## Results by module

Each cell gives the passed cases over the cases tested.

| Module | `full` | `full+compliance` | `no-algorithm` | `no-grammar` |
| --- | ---: | ---: | ---: | ---: |
| `rml-cc` | 28/28 | 28/28 | 28/28 | 28/28 |
| `rml-core` | 58/62 | 62/62 | 62/62 | 62/62 |
| `rml-fnml` | 17/17 | 17/17 | 17/17 | 16/17 |
| `rml-io` | 63/65 | 63/65 | 63/65 | 64/65 |
| `rml-io-registry` | 58/58 | 58/58 | 58/58 | 58/58 |
| `rml-lv` | 30/30 | 30/30 | 24/30 | 30/30 |
| **Total** | **254/260** | **258/260** | **252/260** | **258/260** |

The baseline includes the [module summary](rml-coverage-results/20261216-130033-674206/summary.csv), [all case verdicts](rml-coverage-results/20261216-130033-674206/cases.csv), generated Turtle and stderr. The [failure index](failure-details.csv) identifies the cause and evidence paths for every failed pair.

## Failure breakdown

| Finding | Failed pairs | Affected modules |
| :--- | ---: | :--- |
| Translator bugs | 11 | Core, Functions, Logical Views |
| Underspecified vocabulary | 4 | I/O |
| Unexpected warnings on matching graphs | 3 | I/O |
| **Total** | **18** | |

## How the comparison works

The runner parses generated and expected Turtle with the same fixture-specific base IRI. It uses `same_rules` to decide whether the mappings match and checks raw graph isomorphism to label matches as `exact` or `normalized`. The comparison uses the YARRRML test suite's normalization rules. [rml_compare.py](rml_compare.py)

- Expand RML Core constant and reference shortcuts, RML-FNML constant shortcuts and `rml:class`.
- Drop class assertions implied by the mapping structure, including `rml:TriplesMap`, `rml:Source` and `rml:Target`.
- Make default term types explicit on regular term maps, RML-FNML maps and RML-CC gather maps. Drop `rml:termType` on constant term maps.
- Fold a plain constant with a constant language map into a language-tagged literal and lowercase language tags for comparison.
- Remove stated defaults for UTF-8 encoding, append strategy and disallowing empty collections.
- Copy shared blank nodes once per incoming reference.

No pair passed without normalization. For each graph mismatch, a targeted edit of the generated mapping made the normalized graphs isomorphic. For the translation errors, the input, stderr and corresponding Rust parser branch identify the rejection. These diagnostic edits were applied in memory during the analysis. The saved verdicts reflect the rerun with the updated comparator. All generated mappings and diagnostics matched the original artifacts byte for byte.

The benchmark measures agreement with the bundled mapping graphs. It does not execute the generated mappings against the input data or compare their `output.nq` files.

## RML Core literals · 4 mismatches

- **3 redundant language maps.** For `RMLTC0028c-JSON`, `RMLTC0032a` and `RMLTC0032d`, `full` emits a language-tagged literal and a separate language map for the same tag. The other translators pass all three because the shared comparator treats a plain constant with a constant language map as equivalent to a language-tagged constant. With `full`, the extra map remains a graph difference. Removing it makes each mapping match. [Gaston fixture](rml-coverage/rml-core/RMLTC0032a/mapping.ttl) · [Train fixture](rml-coverage/rml-core/RMLTC0028c-JSON/mapping.ttl) · [Generated mapping](rml-coverage-results/20261216-130033-674206/full/rml-core/RMLTC0032a/actual.ttl)
- **1 extra datatype map on a typed constant.** In `RMLTC0028a-JSON`, `full` emits the expected boolean constant, along with a separate datatype map pointing to `xsd:boolean`. Removing that extra datatype map accounts for the full graph difference. [Fixture](rml-coverage/rml-core/RMLTC0028a-JSON/mapping.ttl) · [Generated mapping](rml-coverage-results/20261216-130033-674206/full/rml-core/RMLTC0028a-JSON/actual.ttl)

## RML-IO sources and targets · 4 mismatches and 3 warning mismatches

- **4 SPARQL CSV vocabulary mismatches.** For `RMLSTC0003`, all four translators map `referenceFormulation: sparqlcsv` to `http://w3id.org/rml/SPARQLCSV`. The reference graph uses `http://www.w3.org/ns/formats/SPARQL_Results_CSV`. The rest of the normalized mapping matches. The YARRRML spec gives no RML IRI for `sparqlcsv`, so this is an open question for the spec rather than a translator bug. [Fixture](rml-coverage/rml-io/RMLSTC0003/mapping.ttl) · [Generated mapping](rml-coverage-results/20261216-130033-674206/full/rml-io/RMLSTC0003/actual.ttl)
- **3 unexpected warnings.** `RMLTTC0005b` requests UTF-16 for N-Quads and declares that it expects no warning. `full`, `full+compliance` and `no-algorithm` generate the expected rules but warn about this combination; `no-grammar` does not warn. N-Quads specifies UTF-8, so the warning is defensible. [Fixture](rml-coverage/rml-io/RMLTTC0005b/README.md) · [Example stderr](rml-coverage-results/20261216-130033-674206/full/rml-io/RMLTTC0005b/stderr.log) · [N-Quads specification](https://www.w3.org/TR/n-quads/#sec-mediaReg)

## RML-FNML functions · 1 translation error

`no-grammar` rejects the nested parameter in `RMLFNMLTC0005-CSV`. The outer function name is present. The parameter value is itself a term map with a nested `value` and `type: iri`. The parser passes the nested mapping to its generic expression handler, whose mapping branch requires a function key. The diagnostic is `missing function`, and the CLI emits no Turtle. [Input](rml-coverage/rml-fnml/RMLFNMLTC0005-CSV/mapping.yml) · [Parameter parsing](../implementations/no-grammar/translator/src/term.rs#L637-L670) · [Expression parsing](../implementations/no-grammar/translator/src/term.rs#L127-L135) · [stderr](rml-coverage-results/20261216-130033-674206/no-grammar/rml-fnml/RMLFNMLTC0005-CSV/stderr.log)

## RML Logical Views · 6 translation errors

`no-algorithm` rejects the bare root index in `$(#)`. Its scope check strips a trailing `.#` for field-qualified indices and then looks up the remaining string in the declared field set. A bare `#` has no such suffix and fails the lookup. RML-LV defines `#` as an implicit, referenceable root index. The affected cases are `RMLLVTC0003a`, `RMLLVTC0004a`, `RMLLVTC0006f`, `RMLLVTC0007a`, `RMLLVTC0007b` and `RMLLVTC0007c`. [Scope check](../implementations/no-algorithm/translator/src/term.rs#L129-L135) · [Example input](rml-coverage/rml-lv/RMLLVTC0003a/mapping.yml) · [Example stderr](rml-coverage-results/20261216-130033-674206/no-algorithm/rml-lv/RMLLVTC0003a/stderr.log) · [RML-LV iterator definition](<../implementations/full/rml-modules/RML Logical Views.html#logical-view-iterator>)

## RML-CC and RML-IO Registry · 0 failures

Every translator passed all 28 collection and container cases and all 58 registry cases.

## Baseline history

The first version of this baseline used a narrower normalization of the runner's own and recorded 259 failed pairs. A rerun with the test suite's normalization produced identical generated mappings; only the verdicts, the summary and the build logs changed. The previous normalization made default term types explicit only for subject, predicate, object and graph maps, and kept `rml:Target` assertions. Under the test suite's normalization, 236 pairs pass that failed before:

| Previous cause | Pairs |
| --- | ---: |
| RML-CC gather map without the default `rml:BlankNode` or `rml:IRI` head type | 89 |
| RML-IO file target without the implied `rdf:type rml:Target` (3 more still fail on their warning) | 85 |
| RML-FNML input value map without the default `rml:Literal` or `rml:IRI` term type | 59 |
| RML Core dynamic language map with an explicit `rml:termType rml:Literal` (`RMLTC0031c-JSON`) | 3 |

In each of these, the generated mapping states the same rules as the fixture and leaves out what RML implies.

The comparator update to upstream commit `6e65c8a` accounts for five additional passes. `full+compliance` now passes `RMLTC0028c-JSON`, and `no-algorithm` and `no-grammar` each now pass `RMLTC0032a` and `RMLTC0032d`. The update also compares language tags case-insensitively. The remaining language mismatches come from the redundant language map emitted by `full`. [Upstream comparator](https://github.com/kg-construct/yarrrml/blob/6e65c8ae1ac00080285a88e2f518461ff77839ec/test-cases/tools/rml_compare.py)
