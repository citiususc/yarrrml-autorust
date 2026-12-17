use oxrdf::{
    graph::{CanonicalizationAlgorithm, CanonicalizationHashAlgorithm},
    Graph,
};
use oxttl::TurtleParser;

pub const BASE: &str = "https://verification.invalid/fixtures/mapping.ttl";

pub fn parse(input: &str) -> Result<Graph, String> {
    let triples = TurtleParser::new()
        .with_base_iri(BASE)
        .expect("fixed fixture base IRI")
        .for_slice(input.as_bytes());
    let mut graph = Graph::new();
    for triple in triples {
        graph.insert(&triple.map_err(|error| error.to_string())?);
    }
    Ok(graph)
}

pub fn isomorphic(mut left: Graph, mut right: Graph) -> bool {
    let algorithm = CanonicalizationAlgorithm::Rdfc10 {
        hash_algorithm: CanonicalizationHashAlgorithm::Sha256,
    };
    left.canonicalize(algorithm);
    right.canonicalize(algorithm);
    left == right
}
