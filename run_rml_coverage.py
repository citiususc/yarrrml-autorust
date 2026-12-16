#!/usr/bin/env python3
# /// script
# requires-python = ">=3.10"
# dependencies = ["pyoxigraph==0.5.13"]
# ///
"""Run the four YARRRML translators against the local RML coverage suite."""

import argparse
from collections import Counter, defaultdict
import csv
from datetime import datetime
import math
from pathlib import Path
import re
import subprocess
import sys

from pyoxigraph import (
    BlankNode, CanonicalizationAlgorithm, Dataset, NamedNode, Quad, RdfFormat, parse,
)


ROOT = Path(__file__).resolve().parent
PROJECTS = {
    "full": ROOT / "full/translator/translator",
    "full+compliance": ROOT / "full+compliance/translator",
    "no-algorithm": ROOT / "no-algorithm/translator",
    "no-grammar": ROOT / "no-grammar/translator",
}
BINARY = "yarrrml-translator"
BASE_IRI = re.compile(r"^\*\*Default Base IRI\*\*:\s+(\S+)$", re.MULTILINE)
WARNING = re.compile(rb"^warning:", re.MULTILINE | re.IGNORECASE)
EXPECT_WARNING = re.compile(r"^\*\*Warning expected\?\*\*\s+(Yes|No)$", re.MULTILINE)
RDF_TYPE = NamedNode("http://www.w3.org/1999/02/22-rdf-syntax-ns#type")
STATUSES = (
    "exact", "normalized", "mismatch", "translation_error", "invalid_turtle",
    "invalid_fixture", "timeout", "build_error",
)


def rml(name):
    return NamedNode(f"http://w3id.org/rml/{name}")


def turtle(data, base):
    return Dataset(parse(input=data, format=RdfFormat.TURTLE, base_iri=base))


def canonical(graph):
    copy = Dataset(graph)
    copy.canonicalize(CanonicalizationAlgorithm.RDFC_1_0)
    return copy


def normalize(graph):
    result = Dataset(graph)
    for shortcut in ("subject", "predicate", "object", "graph", "datatype", "language"):
        for triple in list(result.quads_for_predicate(rml(shortcut))):
            term_map = BlankNode()
            result.remove(triple)
            result.add(Quad(triple.subject, rml(f"{shortcut}Map"), term_map))
            result.add(Quad(term_map, rml("constant"), triple.object))

    for triple in list(result.quads_for_predicate(rml("class"))):
        parents = [
            link.subject for link in result.quads_for_object(triple.subject)
            if link.predicate == rml("subjectMap")
        ]
        if not parents:
            continue
        result.remove(triple)
        for parent in parents:
            pom, predicate_map, object_map = BlankNode(), BlankNode(), BlankNode()
            for quad in (
                Quad(parent, rml("predicateObjectMap"), pom),
                Quad(pom, rml("predicateMap"), predicate_map),
                Quad(pom, rml("objectMap"), object_map),
                Quad(predicate_map, rml("constant"), RDF_TYPE),
                Quad(object_map, rml("constant"), triple.object),
            ):
                result.add(quad)

    # Remove redundant types only where the mapping structure implies them.
    class_properties = {
        rml("TriplesMap"): rml("subjectMap"),
        rml("LogicalSource"): rml("source"),
        rml("LogicalView"): rml("viewOn"),
        rml("LogicalTarget"): rml("target"),
        rml("RefObjectMap"): rml("parentTriplesMap"),
    }
    for triple in list(result.quads_for_predicate(RDF_TYPE)):
        prop = class_properties.get(triple.object)
        if prop and any(q.predicate == prop for q in result.quads_for_subject(triple.subject)):
            result.remove(triple)
        elif triple.object == rml("Source") and any(
            q.predicate == rml("source") for q in result.quads_for_object(triple.subject)
        ):
            result.remove(triple)

    # Compare explicit and implicit Core/FNML term types for ordinary term maps.
    literal_expressions = {
        rml(name) for name in ("reference", "languageMap", "datatypeMap", "functionExecution")
    }
    roles = defaultdict(set)
    for role in ("subjectMap", "predicateMap", "objectMap", "graphMap"):
        for triple in result.quads_for_predicate(rml(role)):
            if isinstance(triple.object, (NamedNode, BlankNode)):
                roles[triple.object].add(role)
    for node, node_roles in roles.items():
        quads = list(result.quads_for_subject(node))
        properties = {quad.predicate for quad in quads}
        term_types = [quad for quad in quads if quad.predicate == rml("termType")]
        if rml("constant") in properties:
            for quad in term_types:
                result.remove(quad)
        elif len(term_types) == 1 and not properties & {rml("parentTriplesMap"), rml("gather")}:
            defaults = {
                rml("Literal") if role == "objectMap" and properties & literal_expressions else rml("IRI")
                for role in node_roles
            }
            if defaults == {term_types[0].object}:
                result.remove(term_types[0])

    return result


def read_fixture(case):
    notes = (case / "README.md").read_text(encoding="utf-8")
    base = BASE_IRI.search(notes)
    if base is None:
        raise ValueError("Missing Default Base IRI in README.md")
    warning = EXPECT_WARNING.search(notes)
    expected_warning = None if warning is None else warning[1] == "Yes"
    reference = turtle((case / "mapping.ttl").read_bytes(), base[1])
    return base[1], expected_warning, canonical(reference), canonical(normalize(reference))


def build(project, log, no_build):
    target = project / "target"
    binary = target / "release" / BINARY
    if not no_build:
        with log.open("wb") as stream:
            try:
                code = subprocess.run(
                    ["cargo", "build", "--release", "--locked", "--bin", BINARY,
                     "--target-dir", str(target)],
                    cwd=project, stdout=stream, stderr=subprocess.STDOUT, check=False,
                ).returncode
            except OSError as error:
                stream.write(f"{error}\n".encode())
                return None, f"Could not start Cargo: {error}"
        if code != 0:
            return None, f"Cargo exited with code {code}. See {log.name}."
    if not binary.is_file():
        return None, f"Missing executable: {binary}"
    return binary, ""


def run_case(binary, case, fixture, artifacts, timeout):
    artifacts.mkdir(parents=True)
    with (artifacts / "actual.ttl").open("wb") as stdout, (artifacts / "stderr.log").open("wb") as stderr:
        try:
            code = subprocess.run(
                [str(binary), "mapping.yml"], cwd=case, stdout=stdout, stderr=stderr,
                timeout=timeout, check=False,
            ).returncode
        except subprocess.TimeoutExpired:
            return "timeout", "", "", "", f"Exceeded {timeout:g}s"
        except OSError as error:
            return "translation_error", "", "", "", str(error)

    warnings = len(WARNING.findall((artifacts / "stderr.log").read_bytes()))
    if code != 0:
        return "translation_error", code, warnings, "", "See stderr.log"
    if isinstance(fixture, str):
        return "invalid_fixture", code, warnings, "", fixture

    base, expected_warning, reference, normalized_reference = fixture
    warning_mismatch = expected_warning is not None and bool(warnings) != expected_warning
    try:
        actual = turtle((artifacts / "actual.ttl").read_bytes(), base)
    except (SyntaxError, ValueError) as error:
        return "invalid_turtle", code, warnings, warning_mismatch, str(error)

    if canonical(actual) == reference:
        return "exact", code, warnings, warning_mismatch, ""
    if canonical(normalize(actual)) == normalized_reference:
        return "normalized", code, warnings, warning_mismatch, ""
    detail = f"Generated RDF has {len(actual)} triples. Reference has {len(reference)}."
    return "mismatch", code, warnings, warning_mismatch, detail


def main():
    suite = ROOT / "rml-coverage"
    modules = sorted({path.parent.parent.name for path in suite.glob("*/*/mapping.yml")})
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--implementation", action="append", choices=PROJECTS, help="Repeat to select multiple implementations")
    parser.add_argument("--module", action="append", choices=modules, help="Repeat to select multiple modules")
    parser.add_argument("--output-dir", type=Path, help="New directory for CSVs, build logs and case artifacts")
    parser.add_argument("--no-build", action="store_true", help="Reuse the existing release binaries")
    parser.add_argument("--timeout", type=float, default=30, help="Seconds allowed per translation (default: 30)")
    args = parser.parse_args()
    if not math.isfinite(args.timeout) or args.timeout <= 0:
        parser.error("--timeout must be a positive, finite number")
    implementations = [name for name in PROJECTS if not args.implementation or name in args.implementation]
    cases = sorted(
        path.parent for path in suite.glob("*/*/mapping.yml")
        if not args.module or path.parent.parent.name in args.module
    )
    if not cases:
        parser.error(f"no cases found under {suite}")

    output = args.output_dir or ROOT / "rml-coverage-results" / datetime.now().strftime("%Y%m%d-%H%M%S-%f")
    output = output.resolve()
    try:
        output.mkdir(parents=True, exist_ok=False)
    except OSError as error:
        parser.error(str(error))

    print(f"Results: {output}", flush=True)
    fixtures = {}
    for case in cases:
        try:
            fixtures[case] = read_fixture(case)
        except (OSError, ValueError, SyntaxError) as error:
            fixtures[case] = str(error)

    counts = {}
    with (output / "cases.csv").open("w", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow((
            "implementation", "module", "case", "status", "exit_code", "warnings",
            "warning_mismatch", "detail", "artifacts",
        ))
        for implementation in implementations:
            print(f"{implementation}: {len(cases)} cases", flush=True)
            binary, error = build(PROJECTS[implementation], output / f"build-{implementation}.log", args.no_build)
            for case in cases:
                module, case_id = case.relative_to(suite).parts
                artifacts = Path(implementation, module, case_id)
                if binary is None:
                    result = "build_error", "", "", "", error
                else:
                    result = run_case(binary, case, fixtures[case], output / artifacts, args.timeout)
                status, _, warnings, warning_mismatch, _ = result
                writer.writerow((implementation, module, case_id, *result, artifacts if binary else ""))
                count = counts.setdefault((implementation, module), Counter())
                count[status] += 1
                count["total"] += 1
                count["cases_with_warnings"] += bool(warnings)
                count["warning_mismatches"] += bool(warning_mismatch)
                count["failed"] += status not in {"exact", "normalized"} or bool(warning_mismatch)
            stream.flush()

    with (output / "summary.csv").open("w", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream)
        fields = ("total", *STATUSES, "cases_with_warnings", "warning_mismatches", "failed")
        writer.writerow(("implementation", "module", *fields))
        for (implementation, module), count in counts.items():
            writer.writerow((implementation, module, *(count[field] for field in fields)))
            passed = count["total"] - count["failed"]
            print(f"{implementation:16} {module:16} {passed:3}/{count['total']:<3} passed")
    return int(any(count["failed"] for count in counts.values()))


if __name__ == "__main__":
    sys.exit(main())
