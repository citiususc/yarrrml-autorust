mod mapping;
mod source;
mod term;
mod yaml;

use oxiri::{Iri, IriRef};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use yaml::{Map, Value, get, property};

pub type Result<T> = std::result::Result<T, String>;

fn error<T>(message: impl Into<String>) -> Result<T> {
    Err(message.into())
}

const RML: &str = "http://w3id.org/rml/";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
const FN: &str = "http://w3id.org/rml/fn/";
const FOAF: &str = "http://xmlns.com/foaf/0.1/";
const VOID: &str = "http://rdfs.org/ns/void#";
const DC: &str = "http://purl.org/dc/terms/";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";

pub struct Translation {
    pub turtle: String,
    pub warnings: Vec<String>,
}

#[derive(Default)]
struct Translator {
    turtle: String,
    warnings: Vec<String>,
    blank_nodes: usize,
    references: usize,
    names: HashSet<String>,
    prefixes: HashMap<String, String>,
    base: Option<String>,
    rule_base: Option<Iri<String>>,
    source_definitions: Map,
    sources: HashMap<String, Vec<String>>,
    active_sources: HashSet<String>,
    targets: HashMap<String, String>,
    mapping_ids: HashMap<String, Vec<String>>,
    triples_maps: Vec<String>,
    thing_indices: HashMap<(bool, String), std::ops::Range<usize>>,
    source_owner: Option<(bool, String)>,
}

pub fn translate(input: &str) -> Result<Translation> {
    let root = yaml::parse(input)?;
    let mut translator = Translator::default();
    translator.document(&root)?;
    Ok(Translation {
        turtle: translator.turtle,
        warnings: translator.warnings,
    })
}

impl Translator {
    fn document(&mut self, root: &Value) -> Result<()> {
        let root = self.keys(
            root,
            "document",
            &[
                "prefixes", "base", "ruleBase", "sources", "targets", "mappings", "authors",
            ],
        )?;
        self.base = absolute_property(&root, "base")?;
        self.rule_base = absolute_property(&root, "ruleBase")?
            .map(|value| Iri::parse(value).expect("validated rule base"));
        self.prefixes = include_str!("prefixes.txt")
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(key, value)| (key.into(), value.into()))
            .collect();
        if let Some(prefixes) = get(&root, "prefixes") {
            for (key, value) in prefixes.map("prefixes")? {
                if !valid_prefix(key) {
                    return error(format!("invalid prefix {key:?}"));
                }
                let value = value.text("namespace")?;
                iri_reference(value)?;
                self.prefixes.insert(key.clone(), value.into());
            }
        }
        self.index_things(&root);
        if let Some(sources) = get(&root, "sources") {
            self.source_definitions = sources.map("sources")?.clone();
            for (name, _) in self.source_definitions.clone() {
                self.named_source(&name)?;
            }
        }
        if let Some(targets) = get(&root, "targets") {
            for (name, value) in targets.map("targets")? {
                let id = self.rule(name)?;
                self.target(value, &id)?;
                self.targets.insert(name.clone(), id);
            }
        }
        self.mappings(get(&root, "mappings"))?;
        if let Some(authors) = get(&root, "authors") {
            self.authors(authors)?;
        }
        Ok(())
    }

    fn warn(&mut self, warning: impl Into<String>) {
        let warning = warning.into();
        if !self.warnings.contains(&warning) {
            self.warnings.push(warning);
        }
    }

    fn keys(&mut self, value: &Value, context: &str, allowed: &[&str]) -> Result<Map> {
        let mut result = Vec::new();
        for (key, value) in value.map(context)? {
            let canonical = if allowed.contains(&key.as_str()) {
                key.as_str()
            } else {
                alias(key)
            };
            if !allowed.contains(&canonical) {
                self.warn(format!("unknown key {key:?} in {context}"));
                continue;
            }
            if let Some(index) = result.iter().position(|(name, _)| name == canonical) {
                self.warn(format!("multiple spellings of {canonical:?} in {context}"));
                result.remove(index);
            }
            result.push((canonical.into(), value.clone()));
        }
        Ok(result)
    }

    fn rule(&mut self, name: &str) -> Result<String> {
        if !self.names.insert(name.into()) {
            return error(format!("duplicate rule name {name:?}"));
        }
        self.existing_rule_id(name)
    }

    fn existing_rule_id(&self, name: &str) -> Result<String> {
        let mut fragment = String::from("#");
        for ch in name.chars() {
            if iunreserved(ch) {
                fragment.push(ch);
            } else {
                for byte in ch.encode_utf8(&mut [0; 4]).bytes() {
                    write!(fragment, "%{byte:02X}").unwrap();
                }
            }
        }
        if let Some(base) = &self.rule_base {
            return Ok(iri(base
                .resolve(&fragment)
                .map_err(|error| error.to_string())?
                .as_str()));
        }
        Ok(iri(&fragment))
    }

    fn node(&mut self) -> String {
        self.blank_nodes += 1;
        format!("_:b{}", self.blank_nodes)
    }

    fn triple(&mut self, subject: &str, predicate: &str, object: &str) {
        writeln!(self.turtle, "{subject} <{predicate}> {object} .").unwrap();
    }

    fn rml(&mut self, subject: &str, property: &str, object: &str) {
        self.triple(subject, &format!("{RML}{property}"), object);
    }

    fn class(&mut self, subject: &str, class: &str) {
        self.triple(subject, &format!("{RDF}type"), &iri(class));
    }

    fn list(&mut self, values: impl DoubleEndedIterator<Item = String>) -> String {
        let mut tail = iri(&format!("{RDF}nil"));
        for value in values.rev() {
            let node = self.node();
            self.triple(&node, &format!("{RDF}first"), &value);
            self.triple(&node, &format!("{RDF}rest"), &tail);
            tail = node;
        }
        tail
    }

    fn authors(&mut self, authors: &Value) -> Result<()> {
        let dataset = self.rule("rules")?;
        self.class(&dataset, &format!("{VOID}Dataset"));
        for author in authors.items() {
            let id = match author {
                Value::Map(_) => {
                    let person = self.keys(author, "author", &["name", "email", "website"])?;
                    self.author_person(
                        property(&person, "name")?,
                        property(&person, "email")?,
                        property(&person, "website")?,
                    )?
                }
                _ => {
                    let author = author.text("author")?;
                    if Iri::parse(author).is_ok() {
                        iri(author)
                    } else {
                        let parts = AUTHOR.captures(author).ok_or("invalid author shorthand")?;
                        self.author_person(
                            parts.get(1).map(|name| name.as_str().trim()),
                            parts.get(2).map(|email| email.as_str()),
                            parts.get(3).map(|website| website.as_str()),
                        )?
                    }
                }
            };
            self.triple(&dataset, &format!("{DC}contributor"), &id);
        }
        for tm in self.triples_maps.clone() {
            self.triple(&dataset, &format!("{VOID}exampleResource"), &tm);
        }
        Ok(())
    }

    fn author_person(
        &mut self,
        name: Option<&str>,
        email: Option<&str>,
        website: Option<&str>,
    ) -> Result<String> {
        let person = self.node();
        self.class(&person, &format!("{FOAF}Person"));
        if let Some(name) = name {
            self.triple(&person, &format!("{RDFS}label"), &literal(name));
        }
        if let Some(email) = email {
            let email = format!("mailto:{email}");
            self.triple(&person, &format!("{FOAF}mbox"), &absolute_iri(&email)?);
        }
        if let Some(website) = website {
            self.triple(&person, &format!("{FOAF}homepage"), &absolute_iri(website)?);
        }
        Ok(person)
    }
}

static AUTHOR: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r#"^\s*([^<>()]+?)(?:\s*<([^\s"<>()]+)>)?(?:\s*\(([^\s"<>()]+)\))?\s*$"#)
        .unwrap()
});

fn absolute_property(map: &Map, key: &str) -> Result<Option<String>> {
    property(map, key)?
        .map(|value| {
            Iri::parse(value).map_err(|error| format!("{key} must be an absolute IRI: {error}"))?;
            Ok(value.into())
        })
        .transpose()
}

fn absolute_iri(value: &str) -> Result<String> {
    Iri::parse(value).map_err(|error| format!("invalid absolute IRI {value:?}: {error}"))?;
    Ok(iri(value))
}

fn iri_reference(value: &str) -> Result<()> {
    IriRef::parse(value).map_err(|error| format!("invalid IRI reference {value:?}: {error}"))?;
    Ok(())
}

fn iri(value: &str) -> String {
    format!("<{value}>")
}

fn vocabulary(value: &str) -> String {
    iri(&format!("{RML}{value}"))
}

fn literal(value: &str) -> String {
    let mut turtle = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => turtle.push_str("\\\""),
            '\\' => turtle.push_str("\\\\"),
            '\n' => turtle.push_str("\\n"),
            '\r' => turtle.push_str("\\r"),
            '\t' => turtle.push_str("\\t"),
            ch if ch.is_control() => write!(turtle, "\\u{:04X}", ch as u32).unwrap(),
            ch => turtle.push(ch),
        }
    }
    turtle.push('"');
    turtle
}

fn iunreserved(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
        || matches!(ch,
        '-' | '.' | '_' | '~' | '\u{A0}'..='\u{D7FF}' | '\u{F900}'..='\u{FDCF}' |
        '\u{FDF0}'..='\u{FFEF}')
        || ((0x10000..=0xEFFFD).contains(&(ch as u32))
            && ((ch as u32) & 0xFFFF) <= 0xFFFD
            && !(0xE0000..0xE1000).contains(&(ch as u32)))
}

fn valid_prefix(prefix: &str) -> bool {
    fn base(ch: char) -> bool {
        matches!(ch, 'A'..='Z' | 'a'..='z' | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}' |
            '\u{F8}'..='\u{2FF}' | '\u{370}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}' |
            '\u{200C}'..='\u{200D}' | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}' |
            '\u{3001}'..='\u{D7FF}' | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}' |
            '\u{10000}'..='\u{EFFFF}')
    }
    let mut chars = prefix.chars();
    chars.next().is_some_and(base)
        && !prefix.ends_with('.')
        && chars.all(|ch| {
            base(ch)
                || matches!(ch, '-' | '_' | '.' | '0'..='9' |
            '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
        })
}

fn alias(key: &str) -> &str {
    match key {
        "mapping" | "m" => "mappings",
        "subject" | "s" => "subjects",
        "predicate" | "p" => "predicates",
        "inversepredicate" | "i" => "inversepredicates",
        "object" | "o" => "objects",
        "predicateobject" | "po" => "predicateobjects",
        "fn" | "f" => "function",
        "pms" => "parameters",
        "pm" => "parameter",
        "v" => "value",
        "author" | "a" => "authors",
        "source" => "sources",
        "target" | "t" => "targets",
        "nullValue" => "nullValues",
        "condition" | "c" => "conditions",
        "graph" | "g" => "graphs",
        _ => key,
    }
}
