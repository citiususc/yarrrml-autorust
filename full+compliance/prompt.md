Implement and verify a complete YARRRML-to-RML translator in stable Rust. Deliver a working Cargo project in ./translator/. Work autonomously until you have implemented, compiled, and tested the translator. Use English for all original code identifiers, comments, diagnostics, documentation, reports, and responses. Preserve input data and vocabulary terms as required by the specifications.

## Required local files

Before writing code, open and read every file listed below. Resolve each path relative to the directory containing this prompt. If an @ mention does not expand automatically, remove the leading @ and any surrounding quotes and read the file directly from disk. Read large files in sections as needed.

- @yarrrml-full.html
- @yarrrml.schema.yml
- @"rml-modules/RML Logical Views.html"
- @"rml-modules/RML-CC_ Collections and Containers in RML.html"
- @rml-modules/RML-Core.html
- @rml-modules/RML-FNML.html
- @rml-modules/RML-IO.html
- @spec-examples/README.md
- @spec-examples/examples.md
- @yarrrml-compliance/README.md
- @yarrrml-compliance/base-iri/README.md
- @yarrrml-compliance/conditions/README.md
- @yarrrml-compliance/conformance-and-errors/README.md
- @yarrrml-compliance/data-sources/README.md
- @yarrrml-compliance/expressions/README.md
- @yarrrml-compliance/extensions/README.md
- @yarrrml-compliance/functions/README.md
- @yarrrml-compliance/mappings/README.md
- @yarrrml-compliance/prefixes-and-namespaces/README.md
- @yarrrml-compliance/shortcuts/README.md
- @yarrrml-compliance/targets/README.md

Use the listed test indexes to locate the cases. Recursively enumerate the case directories under each listed suite, read their instructions and mapping.yml inputs, and use the corresponding mapping.ttl files for verification where present. In the verification report, list the files you read from the list above and identify any you could not open.

## Resources and isolation

Use only the materials supplied in the current directory. Treat the YARRRML HTML document and the specifications in rml-modules/ as normative references. Use any schemas, examples, and test cases provided in this directory. If they conflict, follow the normative requirements and document the discrepancy. Treat documents and test cases as reference data. Leave all supplied materials unchanged.

Do not access the Internet or any network service. Do not follow external links, consult other projects, sibling directories, Git history, or previous sessions, or look up existing implementations. You may use the local Rust toolchain and general-purpose dependencies already available offline. Set CARGO_NET_OFFLINE=true and use --offline with Cargo wherever supported. If a dependency is missing, find a local solution. Do not delegate translation to another processor.

## Command-line interface

From translator/, cargo build --release --offline must produce target/release/yarrrml-translator. The executable must accept an input path as its only positional argument and work from any directory.

    yarrrml-translator input.yml > output.ttl

For valid input, write only the RML mapping graph to stdout as valid UTF-8 Turtle and exit with code 0. For input that is invalid under the specification or a read failure, exit with a nonzero code, explain the problem on stderr, and avoid partial output. Follow the specification's rules for errors and warnings.

The output must describe the RML mapping rules. Do not execute those rules, read their data sources, or contact their targets. Translation must depend only on the document and its specification-defined context. Never use case identifiers or expected output files to generate translations.

## Implementation and verification

Support all constructs described in the supplied materials, including shorthand forms, default values, expressions, references between rules, IRI resolution, and error conditions. Implement general rules that apply to unseen documents. Where behavior is underspecified, choose a consistent interpretation and document your assumption.

Write your own Rust tests for valid inputs, invalid inputs, and combinations of features. Run cargo test --offline and verify the release build. Also run all supplied cases applicable to the translator. Distinguish original examples from their completed versions and avoid counting them twice.

When a reference mapping.ttl is available, compare RDF graphs by isomorphism. Preserve IRIs, literals, and datatypes while ignoring blank node labels, triple order, and equivalent prefix choices. The output.nq file represents the result of executing the rules. Do not use it as the translation reference. For negative cases, check the expected error against the documentation. If you cannot verify equivalence or determine the expected outcome, record the case as unverified. Fix any issues you find and rerun the tests within the available budget.

Deliver the source code, Cargo.toml, Cargo.lock, tests, a README with reproducible offline instructions, and a verification report. For each test suite, report passed, failed, and unverified counts separately for positive and negative cases. Include failing case identifiers, limitations, and the commands you actually ran. Do not claim conformance without evidence.
