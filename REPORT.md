# Why the RML coverage cases fail

The four translators completed **1,040 implementation–case evaluations**. The baseline recorded **1,025 passes after normalization, 8 graph mismatches and 7 translation errors**. Three of the passes produced a warning that the fixture did not expect; these count as failures, for a total of **18 failed pairs**. All four translators built successfully. Every reference mapping and every generated mapping from a successful translation parsed as Turtle.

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

The failures fall into three groups:

- **Translator bugs** (11 pairs): `no-algorithm` rejects the root index `$(#)` of a logical view (6), `full` keeps a language or datatype map next to a constant that already carries the tag or datatype (4), and `no-grammar` rejects a function parameter written as a term map (1).
- **Undefined expectations** (4 pairs): the YARRRML spec defines no RML IRI for `sparqlcsv`.
- **Warnings** (3 pairs): three translators warn about UTF-16 for N-Quads where the fixture expects no warning.

## How the comparison works

The runner parses generated and expected Turtle with the same fixture-specific base IRI. A pair passes exactly when the two graphs are isomorphic, and after normalization when the normalized graphs are isomorphic. The normalization is the one of the YARRRML test cases, in [rml_compare.py](rml_compare.py), a copy of `tools/rml_compare.py` of the test suite:

- all shortcuts of the RML specs expanded (RML Core constant and reference shortcuts, RML-FNML constant shortcuts) and `rml:class` written as a predicate-object map;
- class assertions that the mapping structure implies dropped (`rml:TriplesMap`, `rml:LogicalSource`, `rml:Source`, `rml:Target`, `rml:LogicalTarget`, `rml:LogicalView` and others);
- default term types made explicit, for ordinary term maps and also for RML-FNML input value, function, parameter and return maps and for RML-CC gather maps (a blank node without a template, an IRI with one); `rml:termType` dropped on constant term maps;
- a plain constant with a constant language map written as the language-tagged constant (`rml:constant "train"; rml:language "en"` as `rml:constant "train"@en`), which RML Core 8.5 makes the same term;
- language tags compared in lowercase, as RDF 1.1 allows (`"x"@fr-BE` and `"x"@fr-be` compare equal);
- the defaults `rml:encoding rml:UTF-8`, `rml:strategy rml:append` and `rml:allowEmptyListAndContainer false` dropped;
- a blank node shared by several rules treated as one copy per rule.

No pair passed without normalization. For each graph mismatch, a targeted edit of the generated mapping made the normalized graphs isomorphic. For the translation errors, the input, stderr and corresponding Rust parser branch identify the rejection. These diagnostic edits were applied in memory during the analysis. The saved verdicts and artifacts reflect the original run.

The benchmark measures agreement with the bundled mapping graphs. It does not execute the generated mappings against the input data or compare their `output.nq` files.

## RML Core literals · 4 mismatches

`full` writes a constant with a constant language or datatype as one literal, and then still emits the language or datatype map. [`emit_term_value`](full/translator/translator/src/compiler.rs#L1284-L1298) folds the annotation into the constant; the [annotation loop](full/translator/translator/src/compiler.rs#L1267-L1275) emits it again as a map. Removing that map makes each of the four rule graphs match.

- **3 redundant language maps.** For a constant `value` with a `language`, the fixtures use two RML forms: `RMLTC0032a` and `RMLTC0032d` expect a plain `"Gaston Lagaffe"` with a constant language map, and `RMLTC0028c-JSON` expects the tagged constant `"train"@en`. Both forms generate the same language-tagged string, and the comparison treats them as the same rule, so `full+compliance` (plain constant and language map), `no-algorithm` and `no-grammar` (tagged constant) pass all three. `full` emits the tagged constant plus the language map and fails all three. Its literal has the tag in lowercase (`@fr-be` for `fr-BE`, from the RDF library); the comparison lowercases tags, so that is no difference. [Gaston fixture](rml-coverage/rml-core/RMLTC0032a/mapping.ttl) · [Train fixture](rml-coverage/rml-core/RMLTC0028c-JSON/mapping.ttl) · [`full` output](rml-coverage-results/20261216-130033-674206/full/rml-core/RMLTC0032a/actual.ttl)
- **1 extra datatype map on a typed constant.** In `RMLTC0028a-JSON`, `full` emits the expected boolean constant `"true"^^xsd:boolean` plus a datatype map `xsd:boolean`. [Fixture](rml-coverage/rml-core/RMLTC0028a-JSON/mapping.ttl) · [Generated mapping](rml-coverage-results/20261216-130033-674206/full/rml-core/RMLTC0028a-JSON/actual.ttl)

## RML-IO sources and targets · 4 mismatches and 3 warning mismatches

- **4 SPARQL CSV vocabulary mismatches.** For `RMLSTC0003`, all four translators map `referenceFormulation: sparqlcsv` to `http://w3id.org/rml/SPARQLCSV`. The reference graph uses `http://www.w3.org/ns/formats/SPARQL_Results_CSV`. The rest of the normalized mapping matches. The YARRRML spec gives no RML IRI for `sparqlcsv`, so this is an open question for the spec rather than a translator bug. [Fixture](rml-coverage/rml-io/RMLSTC0003/mapping.ttl) · [Generated mapping](rml-coverage-results/20261216-130033-674206/full/rml-io/RMLSTC0003/actual.ttl)
- **3 unexpected warnings.** `RMLTTC0005b` requests UTF-16 for N-Quads and declares that it expects no warning. `full`, `full+compliance` and `no-algorithm` generate the expected rules but warn about this combination; `no-grammar` does not warn. N-Quads specifies UTF-8, so the warning is defensible. [Fixture](rml-coverage/rml-io/RMLTTC0005b/README.md) · [Example stderr](rml-coverage-results/20261216-130033-674206/full/rml-io/RMLTTC0005b/stderr.log) · [N-Quads specification](https://www.w3.org/TR/n-quads/#sec-mediaReg)

## RML-FNML functions · 1 translation error

`no-grammar` rejects the nested parameter in `RMLFNMLTC0005-CSV`. The outer function name is present. The parameter value is itself a term map with a nested `value` and `type: iri`. The parser passes the nested mapping to its generic expression handler, whose mapping branch requires a function key. The diagnostic is `missing function`, and the CLI emits no Turtle. [Input](rml-coverage/rml-fnml/RMLFNMLTC0005-CSV/mapping.yml) · [Parameter parsing](no-grammar/translator/src/term.rs#L637-L670) · [Expression parsing](no-grammar/translator/src/term.rs#L127-L135) · [stderr](rml-coverage-results/20261216-130033-674206/no-grammar/rml-fnml/RMLFNMLTC0005-CSV/stderr.log)

## RML Logical Views · 6 translation errors

`no-algorithm` rejects the bare root index in `$(#)`. Its scope check strips a trailing `.#` for field-qualified indices and then looks up the remaining string in the declared field set. A bare `#` has no such suffix and fails the lookup. RML-LV defines `#` as an implicit, referenceable root index. The affected cases are `RMLLVTC0003a`, `RMLLVTC0004a`, `RMLLVTC0006f`, `RMLLVTC0007a`, `RMLLVTC0007b` and `RMLLVTC0007c`. [Scope check](no-algorithm/translator/src/term.rs#L129-L135) · [Example input](rml-coverage/rml-lv/RMLLVTC0003a/mapping.yml) · [Example stderr](rml-coverage-results/20261216-130033-674206/no-algorithm/rml-lv/RMLLVTC0003a/stderr.log) · [RML-LV iterator definition](<full/rml-modules/RML Logical Views.html#logical-view-iterator>)

## RML-CC and RML-IO Registry · 0 failures

Every translator passed all 28 collection and container cases and all 58 registry cases.

## Changes from the previous baseline

The first version of this baseline used a narrower normalization of the runner's own and recorded 259 failed pairs. A rerun with the test suite's normalization produced identical generated mappings; only the verdicts, the summary and the build logs changed. The previous normalization made default term types explicit only for subject, predicate, object and graph maps, and kept `rml:Target` assertions. Under the test suite's normalization, 236 pairs pass that failed before:

| Previous cause | Pairs |
| --- | ---: |
| RML-CC gather map without the default `rml:BlankNode` or `rml:IRI` head type | 89 |
| RML-IO file target without the implied `rdf:type rml:Target` (3 more still fail on their warning) | 85 |
| RML-FNML input value map without the default `rml:Literal` or `rml:IRI` term type | 59 |
| RML Core dynamic language map with an explicit `rml:termType rml:Literal` (`RMLTC0031c-JSON`) | 3 |

In each of these, the generated mapping states the same rules as the fixture and leaves out what RML implies.

A later change to the normalization writes a plain constant with a constant language map as the language-tagged constant. The saved verdicts were rescored with it; the generated mappings are unchanged. Five more pairs pass: `RMLTC0028c-JSON` for `full+compliance`, and `RMLTC0032a` and `RMLTC0032d` for `no-algorithm` and `no-grammar`. Before, no translator could pass all three cases, because the fixtures use both forms.

The comparison then also lowercased language tags. A rerun of the `rml-core` cases with it gave the same generated mappings, and a rescore of all saved pairs gave the same verdicts: `full`'s language cases, the only ones where the tag case differs, still fail on the extra language map.
