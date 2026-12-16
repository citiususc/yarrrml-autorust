use oxrdf::dataset::{CanonicalizationAlgorithm, CanonicalizationHashAlgorithm};
use oxrdf::{Graph as RdfGraph, NamedNodeRef, NamedOrBlankNodeRef, TermRef};
use oxttl::TurtleParser;
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, String>;
pub struct Graph(RdfGraph);

pub fn parse(input: &str) -> Result<Graph> {
    let parser = TurtleParser::new()
        .with_base_iri("https://verification.invalid/mapping.ttl")
        .map_err(|error| error.to_string())?;
    let triples = parser
        .for_slice(input.as_bytes())
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    Ok(Graph(triples.into_iter().collect()))
}

impl Graph {
    pub fn without_inferred_rml_triples(&self) -> Self {
        let rml = |local: &str| format!("http://w3id.org/rml/{local}");
        let rdf_type = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
        let has = |node: NamedOrBlankNodeRef<'_>, property: &str| {
            let iri = rml(property);
            self.0
                .triples_for_subject(node)
                .any(|triple| triple.predicate.as_str() == iri)
        };
        let linked = |node: NamedOrBlankNodeRef<'_>, property: &str| {
            let iri = rml(property);
            self.0
                .triples_for_object(node)
                .any(|triple| triple.predicate.as_str() == iri)
        };
        let kept = self.0.iter().filter(|triple| {
            let subject = triple.subject;
            let TermRef::NamedNode(object) = triple.object else {
                return true;
            };
            let predicate = triple.predicate.as_str();
            let object = object.as_str();
            if predicate == rdf_type {
                for (class, property) in [
                    ("LogicalSource", "source"),
                    ("LogicalView", "viewOn"),
                    ("LogicalTarget", "target"),
                    ("RefObjectMap", "parentTriplesMap"),
                ] {
                    if object == rml(class) && has(subject, property) {
                        return false;
                    }
                }
                if object == rml("Source") && linked(subject, "source") {
                    return false;
                }
            }
            if predicate == rml("termType") && object == rml("IRI") && !has(subject, "gather") {
                if ["subjectMap", "graphMap", "predicateMap"]
                    .into_iter()
                    .any(|property| linked(subject, property))
                {
                    return false;
                }
                if linked(subject, "objectMap")
                    && has(subject, "template")
                    && !has(subject, "datatypeMap")
                    && !has(subject, "languageMap")
                {
                    return false;
                }
            }
            true
        });
        Self(kept.map(|triple| triple.into_owned()).collect())
    }

    fn predicates(&self) -> BTreeMap<NamedNodeRef<'_>, usize> {
        let mut counts = BTreeMap::new();
        for triple in &self.0 {
            *counts.entry(triple.predicate).or_default() += 1;
        }
        counts
    }
}

pub fn isomorphic(left: &Graph, right: &Graph) -> Result<()> {
    let a = left.predicates();
    let b = right.predicates();
    if a != b {
        let differences: Vec<_> = a
            .keys()
            .chain(b.keys())
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter_map(|property| {
                let left = a.get(&property).copied().unwrap_or(0);
                let right = b.get(&property).copied().unwrap_or(0);
                (left != right).then(|| format!("{} {left}/{right}", property.as_str()))
            })
            .collect();
        return Err(format!(
            "predicate counts differ (generated/reference): {}",
            differences.join(", ")
        ));
    }
    let mut left = left.0.clone();
    let mut right = right.0.clone();
    left.canonicalize(CanonicalizationAlgorithm::Rdfc10 {
        hash_algorithm: CanonicalizationHashAlgorithm::Sha256,
    });
    right.canonicalize(CanonicalizationAlgorithm::Rdfc10 {
        hash_algorithm: CanonicalizationHashAlgorithm::Sha256,
    });
    if left == right {
        Ok(())
    } else {
        Err("graphs have no blank-node isomorphism".into())
    }
}
