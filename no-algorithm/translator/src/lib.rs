mod access;
mod mapping;
mod term;
mod view;
mod yaml;

use oxiri::{Iri, IriRef};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::rc::Rc;
use yaml::Value;

type Result<T> = std::result::Result<T, String>;
type Properties = Vec<(&'static str, String)>;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const FN: &str = "http://w3id.org/rml/fn/";
const DEFAULT_BASE: &str = "http://example.org/";

pub struct Translation {
    pub turtle: String,
    pub warnings: Vec<String>,
}

pub fn translate(input: &str) -> Result<Translation> {
    let root = yaml::parse(input)?;
    let mut compiler = Compiler::new();
    let root = compiler.keys(
        &root,
        "base ruleBase prefixes sources targets mappings authors",
    )?;
    compiler.rule_base = root
        .optional_string("ruleBase")?
        .map(absolute)
        .transpose()?
        .map(str::to_owned);
    compiler.base = root
        .optional_string("base")?
        .map(absolute)
        .transpose()?
        .map(str::to_owned);
    if let Some(prefixes) = root.get("prefixes").filter(|value| **value != Value::Null) {
        for (name, value) in prefixes.mapping()? {
            if !prefix_name(name) {
                return error(format!("invalid prefix name {name:?}"));
            }
            let namespace = value.string()?;
            IriRef::parse(namespace)
                .map_err(|e| format!("invalid namespace {namespace:?}: {e}"))?;
            compiler.prefixes.insert(name.clone(), namespace.into());
        }
    }

    let sources = definitions(&root, "sources")?;
    let targets = definitions(&root, "targets")?;
    let mappings = definitions(&root, "mappings")?;
    compiler.schedule_wot(&root)?;
    compiler.define_access(sources, targets)?;
    compiler.compile_views(sources)?;
    let rules = compiler.compile_mappings(mappings)?;
    if rules.is_empty() {
        compiler.warn("document has no mappings");
    }
    if let Some(authors) = root.get("authors") {
        compiler.authors(authors, &rules)?;
    }
    Ok(Translation {
        turtle: compiler.output,
        warnings: compiler.warnings,
    })
}

struct Compiler {
    output: String,
    warnings: Vec<String>,
    prefixes: HashMap<String, String>,
    names: HashSet<String>,
    sources: HashMap<String, Vec<String>>,
    targets: HashMap<String, String>,
    mappings: HashMap<String, Vec<mapping::Rule>>,
    rule_base: Option<String>,
    base: Option<String>,
    term_base: Option<String>,
    references: usize,
    view_fields: HashMap<String, Rc<HashSet<String>>>,
    field_scope: Option<Rc<HashSet<String>>>,
    wot_count: usize,
    wot_starts: HashMap<(bool, String), usize>,
}

impl Compiler {
    fn new() -> Self {
        let prefixes = include_str!("prefixes.txt")
            .lines()
            .map(|line| {
                let (prefix, namespace) = line.split_once(' ').expect("prefix table entry");
                (prefix.into(), namespace.into())
            })
            .collect();

        Self {
            prefixes,
            output: concat!(
                "@prefix rml: <http://w3id.org/rml/> .\n",
                "@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .\n",
                "@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n",
                "@prefix csvw: <http://www.w3.org/ns/csvw#> .\n",
                "@prefix d2rq: <http://www.wiwiss.fu-berlin.de/suhl/bizer/D2RQ/0.1#> .\n",
                "@prefix sd: <http://www.w3.org/ns/sparql-service-description#> .\n",
                "@prefix dcat: <http://www.w3.org/ns/dcat#> .\n",
                "@prefix td: <https://www.w3.org/2019/wot/td#> .\n",
                "@prefix hctl: <https://www.w3.org/2019/wot/hypermedia#> .\n",
                "@prefix wotsec: <https://www.w3.org/2019/wot/security#> .\n",
                "@prefix void: <http://rdfs.org/ns/void#> .\n",
                "@prefix dc: <http://purl.org/dc/terms/> .\n",
                "@prefix foaf: <http://xmlns.com/foaf/0.1/> .\n",
                "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n",
                "@prefix formats: <http://www.w3.org/ns/formats/> .\n\n",
            )
            .into(),
            warnings: Vec::new(),
            names: HashSet::new(),
            sources: HashMap::new(),
            targets: HashMap::new(),
            mappings: HashMap::new(),
            rule_base: None,
            base: None,
            term_base: None,
            references: 0,
            wot_count: 0,
            view_fields: HashMap::new(),
            field_scope: None,
            wot_starts: HashMap::new(),
        }
    }

    fn warn(&mut self, message: impl Into<String>) {
        let message = message.into();
        if !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }

    fn keys(&mut self, value: &Value, allowed: &str) -> Result<Value> {
        let mut entries: Vec<(String, Value)> = Vec::new();
        for (key, value) in value.mapping()? {
            let alias = match key.as_str() {
                "mapping" | "m" if allowed.split_whitespace().any(|key| key == "mappings") => {
                    "mappings"
                }
                "source" => "sources",
                "target" | "t" => "targets",
                "author" | "a" => "authors",
                "subject" | "s" => "subjects",
                "predicateobject" | "po" => "predicateobjects",
                "predicate" | "p" => "predicates",
                "inversepredicate" | "i" => "inversepredicates",
                "object" | "o" => "objects",
                "graph" | "g" => "graphs",
                "condition" | "c" => "conditions",
                "fn" | "f" => "function",
                "pms" => "parameters",
                "pm" => "parameter",
                "v" => "value",
                "nullValue" => "nullValues",
                _ => key,
            };
            if !allowed.split_whitespace().any(|key| key == alias) {
                self.warn(format!("unknown key {key:?} ignored"));
                continue;
            }
            if entries.iter().any(|(name, _)| name == alias) {
                return error(format!("multiple forms of key {alias:?}"));
            }
            entries.push((alias.into(), value.clone()));
        }
        Ok(Value::Mapping(entries))
    }

    fn name(&mut self, name: &str) -> Result<String> {
        if !self.names.insert(name.into()) {
            return error(format!("duplicate generated rule name {name:?}"));
        }
        let mut fragment = String::from("#");
        for ch in name.chars() {
            if ch.is_ascii_alphanumeric() || "-._~".contains(ch) || ucschar(ch) {
                fragment.push(ch);
            } else {
                for byte in ch.encode_utf8(&mut [0; 4]).bytes() {
                    write!(fragment, "%{byte:02X}").unwrap();
                }
            }
        }
        match &self.rule_base {
            Some(base) => iri(&Iri::parse(base.as_str())
                .unwrap()
                .resolve(&fragment)
                .map_err(|e| e.to_string())?
                .into_inner()),
            None => iri(&fragment),
        }
    }

    fn emit(&mut self, id: &str, values: &Properties) {
        if !values.is_empty() {
            writeln!(self.output, "{id} {} .\n", properties(values)).unwrap();
        }
    }

    fn generated_iri(&self, value: &str) -> Result<String> {
        if Iri::parse(value).is_ok() {
            return iri(value);
        }
        IriRef::parse(value).map_err(|e| format!("invalid IRI expression {value:?}: {e}"))?;
        let base = self
            .term_base
            .as_deref()
            .or(self.base.as_deref())
            .unwrap_or(DEFAULT_BASE);
        let full = format!("{base}{value}");
        absolute(&full)?;
        iri(&full)
    }

    fn authors(&mut self, authors: &Value, rules: &[String]) -> Result<()> {
        let id = self.name("rules")?;
        let mut properties = vec![("a", "void:Dataset".into())];
        for author in authors.items() {
            let description = match author {
                Value::String(value) => {
                    let value = value.trim();
                    if value.contains("://") && Iri::parse(value).is_ok() {
                        properties.push(("dc:contributor", iri(value)?));
                        continue;
                    }
                    author_parts(value)?
                }
                _ => self.keys(author, "name email website")?,
            };
            if description.mapping()?.is_empty() {
                return error("author has no name, email or website");
            }
            let mut person = vec![("a", "foaf:Person".into())];
            if let Some(name) = description.optional_string("name")? {
                person.push(("rdfs:label", literal(name)));
            }
            if let Some(email) = description.optional_string("email")? {
                let email = format!("mailto:{email}");
                person.push(("foaf:mbox", iri(absolute(&email)?)?));
            }
            if let Some(website) = description.optional_string("website")? {
                person.push(("foaf:homepage", iri(absolute(website)?)?));
            }
            properties.push(("dc:contributor", blank(&person)));
        }
        properties.extend(
            rules
                .iter()
                .cloned()
                .map(|rule| ("void:exampleResource", rule)),
        );
        self.emit(&id, &properties);
        Ok(())
    }
}

fn author_parts(value: &str) -> Result<Value> {
    let name_end = value.find(['<', '(']).unwrap_or(value.len());
    let name = value[..name_end].trim_end();
    if name.is_empty() || name.contains(['>', ')']) || name.contains("$(") {
        return error("invalid short author name");
    }
    let mut parts = vec![("name", yaml::string(name))];
    let mut tail = &value[name_end..];
    for (start, end, key) in [('<', '>', "email"), ('(', ')', "website")] {
        if let Some(rest) = tail.strip_prefix(start) {
            let (part, remaining) = rest
                .split_once(end)
                .ok_or("unfinished short author value")?;
            if part.is_empty()
                || part.contains(['<', '>', '(', ')', '"'])
                || part.chars().any(char::is_whitespace)
            {
                return error("invalid short author value");
            }
            parts.push((key, yaml::string(part)));
            tail = remaining.trim_start();
        }
    }
    if !tail.is_empty() {
        return error("invalid short author syntax");
    }
    Ok(yaml::map(&parts))
}

fn definitions<'a>(root: &'a Value, key: &str) -> Result<&'a [(String, Value)]> {
    root.get(key)
        .filter(|value| **value != Value::Null)
        .map_or(Ok(&[]), Value::mapping)
}

fn error<T>(message: impl Into<String>) -> Result<T> {
    Err(message.into())
}

fn absolute(value: &str) -> Result<&str> {
    Iri::parse(value).map_err(|e| format!("expected absolute IRI {value:?}: {e}"))?;
    Ok(value)
}

fn iri(value: &str) -> Result<String> {
    IriRef::parse(value).map_err(|e| format!("invalid IRI {value:?}: {e}"))?;
    Ok(format!("<{value}>"))
}

fn literal(value: &str) -> String {
    let mut result = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' | '\\' => {
                result.push('\\');
                result.push(ch);
            }
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            ch if ch.is_control() => write!(result, "\\u{:04X}", ch as u32).unwrap(),
            _ => result.push(ch),
        }
    }
    result.push('"');
    result
}

fn properties(values: &Properties) -> String {
    values
        .iter()
        .map(|(key, value)| format!("{key} {value}"))
        .collect::<Vec<_>>()
        .join(" ; ")
}

fn blank(values: &Properties) -> String {
    if values.is_empty() {
        "[]".into()
    } else {
        format!("[ {} ]", properties(values))
    }
}

fn list(values: &[String]) -> String {
    format!("( {} )", values.join(" "))
}

fn ucschar(ch: char) -> bool {
    matches!(ch as u32, 0xA0..=0xD7FF | 0xF900..=0xFDCF | 0xFDF0..=0xFFEF)
        || ((0x10000..=0xEFFFD).contains(&(ch as u32))
            && ch as u32 & 0xFFFF <= 0xFFFD
            && !(0xE0000..=0xE0FFF).contains(&(ch as u32)))
}

fn prefix_name(value: &str) -> bool {
    fn base(ch: char) -> bool {
        ch.is_ascii_alphabetic()
            || matches!(ch as u32,
            0xC0..=0xD6 | 0xD8..=0xF6 | 0xF8..=0x2FF | 0x370..=0x37D |
            0x37F..=0x1FFF | 0x200C..=0x200D | 0x2070..=0x218F |
            0x2C00..=0x2FEF | 0x3001..=0xD7FF | 0xF900..=0xFDCF |
            0xFDF0..=0xFFFD | 0x10000..=0xEFFFF)
    }
    let mut chars = value.chars();
    chars.next().is_some_and(base)
        && !value.ends_with('.')
        && chars.all(|ch| {
            base(ch)
                || ch.is_ascii_digit()
                || "_.-·‿⁀".contains(ch)
                || matches!(ch as u32, 0x300..=0x36F)
        })
}
