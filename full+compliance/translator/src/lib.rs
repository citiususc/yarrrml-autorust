mod io_rules;
mod mapping;
mod terms;
mod yaml;

use oxrdf::{BlankNode, Graph, Literal, NamedNode, NamedOrBlankNode, Term, Triple};
use oxttl::TurtleSerializer;
use std::collections::{BTreeMap, BTreeSet};
use yaml::{Value, NULL};

pub type Result<T> = std::result::Result<T, String>;
const RML: &str = "http://w3id.org/rml/";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const FOAF: &str = "http://xmlns.com/foaf/0.1/";
const FN: &str = "http://w3id.org/rml/fn/";
const SD: &str = "http://www.w3.org/ns/sparql-service-description#";

#[derive(Debug)]
pub struct Translation {
    pub turtle: String,
    pub warnings: Vec<String>,
}

pub fn translate(input: &str) -> Result<Translation> {
    let document = yaml::parse(input)?;
    if !matches!(document, Value::Map(_) | Value::Null) {
        return Err("expected a YAML mapping document".into());
    }
    let mut compiler = Compiler::new(&document)?;
    compiler.compile(&document)?;
    let mut triples: Vec<_> = compiler.triples.iter().collect();
    triples.sort_by_cached_key(|triple| triple.to_string());
    let mut writer = TurtleSerializer::new().for_writer(Vec::new());
    for triple in triples {
        writer
            .serialize_triple(triple)
            .map_err(|error| error.to_string())?;
    }
    let turtle = writer.finish().map_err(|error| error.to_string())?;
    Ok(Translation {
        turtle: String::from_utf8(turtle).map_err(|error| error.to_string())?,
        warnings: compiler.warnings.into_iter().collect(),
    })
}

#[derive(Default)]
struct Compiler {
    triples: Graph,
    warnings: BTreeSet<String>,
    blank_count: usize,
    prefixes: BTreeMap<String, String>,
    names: BTreeSet<String>,
    rule_base: String,
    source_rules: BTreeMap<String, Vec<NamedOrBlankNode>>,
    source_defs: Vec<(String, Value)>,
    targets: BTreeMap<String, NamedOrBlankNode>,
    maps: Vec<mapping::Mapping>,
    wot_count: usize,
    source_depth: usize,
    references: usize,
}

fn iri(s: &str) -> NamedNode {
    let mut result = String::new();
    for c in s.chars() {
        if c <= ' ' || "<>\"{}|^\x60\\".contains(c) {
            for b in c.to_string().bytes() {
                result.push_str(&format!("%{b:02X}"));
            }
        } else {
            result.push(c);
        }
    }
    // Generated rule identifiers intentionally remain relative without ruleBase.
    NamedNode::new_unchecked(result)
}

fn literal(s: &str) -> Literal {
    Literal::new_simple_literal(s)
}

fn rml(s: &str) -> NamedNode {
    iri(&format!("{RML}{s}"))
}
fn rdf(s: &str) -> NamedNode {
    iri(&format!("{RDF}{s}"))
}
fn datatype(s: &str) -> NamedNode {
    iri(&format!("{XSD}{s}"))
}

fn scheme(s: &str) -> bool {
    s.split_once(':').is_some_and(|(p, _)| {
        p.starts_with(|c: char| c.is_ascii_alphabetic())
            && p.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"+.-".contains(&c))
    })
}

fn absolute(v: Option<&Value>, key: &str) -> Result<Option<String>> {
    let Some(v) = v else { return Ok(None) };
    let s = v.required(key)?;
    NamedNode::new(s)
        .map(|node| Some(node.into_string()))
        .map_err(|error| format!("{key} must be an absolute IRI: {s} ({error})"))
}

fn keys(key: &str) -> &[&str] {
    match key {
        "mappings" => &["mappings", "mapping", "m"],
        "subjects" => &["subjects", "subject", "s"],
        "predicates" => &["predicates", "predicate", "p"],
        "inversepredicates" => &["inversepredicates", "inversepredicate", "i"],
        "objects" => &["objects", "object", "o"],
        "predicateobjects" => &["predicateobjects", "predicateobject", "po"],
        "function" => &["function", "fn", "f"],
        "parameters" => &["parameters", "pms"],
        "parameter" => &["parameter", "pm"],
        "value" => &["value", "v"],
        "authors" => &["authors", "author", "a"],
        "sources" => &["sources", "source"],
        "targets" => &["targets", "target", "t"],
        "nullValues" => &["nullValues", "nullValue"],
        "conditions" => &["conditions", "condition", "c"],
        "graphs" => &["graphs", "graph", "g"],
        _ => &[],
    }
}

fn property<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    let aliases = keys(key);
    v.entries()
        .iter()
        .rev()
        .find(|(k, _)| k == key || aliases.contains(&k.as_str()))
        .map(|(_, v)| v)
}
fn get<'a>(v: &'a Value, key: &str) -> &'a Value {
    property(v, key).unwrap_or(&NULL)
}

impl Compiler {
    fn new(doc: &Value) -> Result<Self> {
        let rule_base = absolute(doc.get("ruleBase"), "ruleBase")?.unwrap_or_default();
        let mut result = Self {
            rule_base: rule_base.split('#').next().unwrap_or("").into(),
            ..Self::default()
        };
        for line in include_str!("prefixes.txt").lines() {
            if let Some((p, ns)) = line.split_once(' ') {
                result.prefixes.insert(p.into(), ns.into());
            }
        }
        let prefixes = doc.at("prefixes");
        if !matches!(prefixes, Value::Map(_) | Value::Null) {
            return Err("prefixes must be a mapping".into());
        }
        for (p, ns) in prefixes.entries() {
            if !valid_prefix(p) {
                return Err(format!("invalid prefix name {p:?}"));
            }
            result.prefixes.insert(
                p.clone(),
                ns.text().ok_or("prefix requires a namespace")?.to_owned(),
            );
        }
        Ok(result)
    }

    fn validate_keys(&mut self, value: &Value, allowed: &[&str], context: &str) {
        let mut seen = BTreeSet::new();
        for (key, _) in value.entries() {
            if let Some(canonical) = allowed
                .iter()
                .find(|k| **k == key || keys(k).contains(&key.as_str()))
            {
                if !seen.insert(*canonical) {
                    self.warn(format!(
                        "multiple spellings of {canonical} in {context}; the last value is used"
                    ));
                }
            } else {
                self.warn(format!("unknown key {key:?} in {context}"));
            }
        }
    }

    fn warn(&mut self, message: impl Into<String>) {
        self.warnings.insert(message.into());
    }
    fn new_blank(&mut self) -> NamedOrBlankNode {
        self.blank_count += 1;
        BlankNode::new_unchecked(format!("b{}", self.blank_count)).into()
    }
    fn triple(&mut self, s: &NamedOrBlankNode, p: NamedNode, o: impl Into<Term>) {
        self.triples.insert(&Triple::new(s.clone(), p, o));
    }
    fn add(&mut self, s: &NamedOrBlankNode, p: &str, o: impl Into<Term>) {
        self.triple(s, rml(p), o);
    }
    fn kind(&mut self, s: &NamedOrBlankNode, ty: &str) {
        self.triple(s, rdf("type"), rml(ty));
    }
    fn named(&mut self, name: &str) -> Result<NamedOrBlankNode> {
        let mut encoded = String::new();
        for c in name.chars() {
            let code = c as u32;
            let unicode = matches!(code, 0xA0..=0xD7FF | 0xF900..=0xFDCF | 0xFDF0..=0xFFEF)
                || (0x10000..=0xEFFFD).contains(&code)
                    && (code & 0xFFFF) <= 0xFFFD
                    && !(0xE0000..=0xE0FFF).contains(&code);
            if c.is_ascii_alphanumeric() || "._~-".contains(c) || unicode {
                encoded.push(c);
            } else {
                for b in c.to_string().bytes() {
                    encoded.push_str(&format!("%{b:02X}"));
                }
            }
        }
        if !self.names.insert(encoded.clone()) {
            return Err(format!("duplicate rule name {name:?}"));
        }
        Ok(iri(&format!("{}#{encoded}", self.rule_base)).into())
    }
    fn list(&mut self, values: Vec<impl Into<Term>>) -> NamedOrBlankNode {
        let mut tail = NamedOrBlankNode::from(rdf("nil"));
        for value in values.into_iter().rev() {
            let head = self.new_blank();
            self.triple(&head, rdf("first"), value);
            self.triple(&head, rdf("rest"), tail);
            tail = head;
        }
        tail
    }

    fn expand(&self, s: &str) -> String {
        if let Some((p, rest)) = s.split_once(':') {
            if !rest.starts_with("//") && !rest.starts_with([' ', '\t']) {
                if let Some(ns) = self.prefixes.get(p) {
                    return format!("{ns}{rest}");
                }
            }
        }
        s.into()
    }
    fn function_iri(&self, s: &str) -> Result<NamedNode> {
        let s = s.trim();
        let local = |s: &str| {
            s.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        };
        if let Some((prefix, rest)) = s.split_once(':') {
            let url = rest.starts_with("//")
                && scheme(s)
                && !s
                    .chars()
                    .any(|c| c.is_whitespace() || "()<>\",=\\".contains(c));
            let prefixed = valid_prefix(prefix) && (rest.is_empty() || local(rest));
            if url || prefixed {
                return Ok(iri(&self.expand(s)));
            }
        } else if local(s) {
            return Ok(iri(&format!("{FN}{s}")));
        }
        Err(format!(
            "invalid function, parameter, or return identifier {s:?}"
        ))
    }
}

fn valid_prefix(p: &str) -> bool {
    let base = |c: char| {
        matches!(c, 'A'..='Z' | 'a'..='z' | '\u{C0}'..='\u{D6}' |
        '\u{D8}'..='\u{F6}' | '\u{F8}'..='\u{2FF}' | '\u{370}'..='\u{37D}' |
        '\u{37F}'..='\u{1FFF}' | '\u{200C}'..='\u{200D}' | '\u{2070}'..='\u{218F}' |
        '\u{2C00}'..='\u{2FEF}' | '\u{3001}'..='\u{D7FF}' | '\u{F900}'..='\u{FDCF}' |
        '\u{FDF0}'..='\u{FFFD}' | '\u{10000}'..='\u{EFFFF}')
    };
    p.starts_with(base) && !p.ends_with('.') && p.chars().all(|c| base(c) || c.is_ascii_digit()
        || matches!(c, '-' | '_' | '.' | '\u{B7}' | '\u{300}'..='\u{36f}' | '\u{203F}'..='\u{2040}'))
}

fn indexed(name: &str, index: usize, total: usize) -> String {
    if total == 1 {
        name.into()
    } else {
        format!("{name}_{index}")
    }
}
