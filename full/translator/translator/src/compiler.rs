use crate::yaml::{self, Value as V};
use oxrdf::{vocab::rdf, BlankNode, Term as RdfTerm, Triple};
pub(crate) use oxrdf::{Literal, NamedNode, NamedOrBlankNode as Resource};
use oxttl::TurtleSerializer;
use std::collections::{HashMap, HashSet};

pub(crate) const RML: &str = "http://w3id.org/rml/";
pub(crate) const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
pub(crate) const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
const FUNCTION: &str = "http://w3id.org/rml/fn/";
const FOAF: &str = "http://xmlns.com/foaf/0.1/";
const VOID: &str = "http://rdfs.org/ns/void#";
pub(crate) type Result<T> = std::result::Result<T, String>;
pub(crate) const NULL: V = V::Null;
pub(crate) fn iri(s: &str) -> NamedNode {
    let mut out = String::new();
    for c in s.chars() {
        if c <= ' ' || "<>\"{}|^\x60\\".contains(c) {
            for b in c.to_string().bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    // YARRRML rule identifiers may deliberately be relative Turtle IRIs.
    NamedNode::new_unchecked(out)
}
pub(crate) fn rml(name: &str) -> NamedNode {
    iri(&format!("{RML}{name}"))
}
pub(crate) fn lit(s: &str) -> Literal {
    Literal::new_simple_literal(s)
}
fn typed(s: &str, datatype: &str) -> Literal {
    Literal::new_typed_literal(s, iri(datatype))
}
pub(crate) fn absolute(s: &str) -> bool {
    NamedNode::new(s).is_ok()
}
pub(crate) fn required<'a>(v: Option<&'a V>, key: &str) -> Result<&'a V> {
    v.filter(|v| **v != V::Null)
        .ok_or_else(|| format!("missing {key}"))
}

pub(crate) fn get<'a>(map: &'a [(String, V)], aliases: &str) -> Option<&'a V> {
    map.iter()
        .rev()
        .find(|(k, _)| aliases.split_whitespace().any(|s| s == k))
        .map(|(_, v)| v)
}
pub(crate) fn string<'a>(map: &'a [(String, V)], aliases: &str) -> Result<Option<&'a str>> {
    get(map, aliases).map(V::string).transpose()
}
pub(crate) fn split_suffix(s: &str) -> (&str, Option<&str>) {
    if let Some((head, tail)) = s.rsplit_once('~') {
        if !tail.is_empty()
            && tail
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
        {
            return (head, Some(tail));
        }
    }
    (s, None)
}
fn prefix_name(s: &str) -> bool {
    s.starts_with(char::is_alphabetic)
        && !s.ends_with('.')
        && s.chars().all(|c| {
            c.is_alphanumeric() || "_.-·‿⁀".contains(c) || ('\u{300}'..='\u{36f}').contains(&c)
        })
}
#[derive(Clone, Debug)]
pub(crate) struct Expression {
    pub property: &'static str,
    pub text: String,
}
fn template_escape(out: &mut String, s: &str) {
    for c in s.chars() {
        if "{}\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
}
fn expression(s: &str) -> Result<Expression> {
    let mut parts = Vec::new();
    let mut rest = s;
    while let Some((prefix, tail)) = rest.split_once("$(") {
        if !prefix.is_empty() {
            parts.push((false, prefix.replace("\\:", ":")));
        }
        let mut reference = String::new();
        let mut chars = tail.char_indices();
        loop {
            let (index, c) = chars.next().ok_or("unfinished data reference")?;
            match c {
                ')' => {
                    rest = &tail[index + 1..];
                    break;
                }
                '(' => return Err("unescaped '(' in data reference".into()),
                '\\' => reference.push(chars.next().ok_or("unfinished reference escape")?.1),
                _ => reference.push(c),
            }
        }
        parts.push((true, reference));
    }
    if !rest.is_empty() {
        parts.push((false, rest.replace("\\:", ":")));
    }
    match parts.as_slice() {
        [] => Ok(Expression {
            property: "constant",
            text: String::new(),
        }),
        [(reference, s)] => Ok(Expression {
            property: if *reference { "reference" } else { "constant" },
            text: s.clone(),
        }),
        _ => {
            let mut text = String::new();
            for (reference, piece) in parts {
                if reference {
                    text.push('{');
                }
                template_escape(&mut text, &piece);
                if reference {
                    text.push('}');
                }
            }
            Ok(Expression {
                property: "template",
                text,
            })
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Position {
    Subject,
    Predicate,
    Object,
    Class,
    Graph,
    Datatype,
    Language,
    Expression,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum TermType {
    Iri,
    UnsafeIri,
    Uri,
    UnsafeUri,
    Literal,
    Blank,
}
impl TermType {
    fn parse(s: &str) -> Result<Self> {
        match s {
            "iri" => Ok(Self::Iri),
            "unsafeiri" => Ok(Self::UnsafeIri),
            "uri" => Ok(Self::Uri),
            "unsafeuri" => Ok(Self::UnsafeUri),
            "literal" => Ok(Self::Literal),
            "blank" => Ok(Self::Blank),
            _ => Err(format!("unknown term type {s:?}")),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Iri => "IRI",
            Self::UnsafeIri => "UnsafeIRI",
            Self::Uri => "URI",
            Self::UnsafeUri => "UnsafeURI",
            Self::Literal => "Literal",
            Self::Blank => "BlankNode",
        }
    }
    fn is_iri(self) -> bool {
        !matches!(self, Self::Blank | Self::Literal)
    }
}
#[derive(Clone)]
struct Function {
    name: String,
    parameters: Vec<(String, Term)>,
    output: Option<String>,
}
#[derive(Clone)]
enum Form {
    Empty,
    Value(Expression, Option<&'static str>),
    Function(Function),
}
#[derive(Clone)]
struct Gather {
    kind: &'static str,
    members: Vec<Object>,
    strategy: Option<String>,
    empty: Option<bool>,
}
#[derive(Clone)]
struct Term {
    form: Form,
    kind: TermType,
    datatype: Option<Box<Term>>,
    language: Option<Box<Term>>,
    targets: Vec<V>,
    conditions: Vec<Function>,
    gather: Option<Gather>,
}
impl Term {
    fn position_default(position: Position) -> TermType {
        match position {
            Position::Object | Position::Language | Position::Expression => TermType::Literal,
            _ => TermType::Iri,
        }
    }
    fn uses_data(&self) -> bool {
        matches!(&self.form, Form::Value(e, _) if e.property != "constant")
            || matches!(&self.form, Form::Function(f) if f.uses_data())
            || self.datatype.as_ref().is_some_and(|t| t.uses_data())
            || self.language.as_ref().is_some_and(|t| t.uses_data())
            || self.conditions.iter().any(Function::uses_data)
            || self
                .gather
                .as_ref()
                .is_some_and(|g| g.members.iter().any(Object::uses_data))
    }
    fn is_anonymous(&self) -> bool {
        matches!(self.form, Form::Empty)
    }
    fn constant(&self) -> bool {
        matches!(&self.form, Form::Value(e, _) if e.property == "constant")
    }
}
impl Function {
    fn uses_data(&self) -> bool {
        self.parameters.iter().any(|(_, t)| t.uses_data())
    }
}
#[derive(Clone)]
enum Object {
    Term(Box<Term>),
    Reference {
        mappings: Vec<String>,
        joins: Vec<(Expression, Expression)>,
        targets: Vec<V>,
    },
}
impl Object {
    fn uses_data(&self) -> bool {
        match self {
            Self::Term(t) => t.uses_data(),
            Self::Reference { joins, .. } => joins
                .iter()
                .any(|(a, b)| a.property != "constant" || b.property != "constant"),
        }
    }
}
#[derive(Clone)]
struct Combination {
    predicates: Vec<Term>,
    inverse: Vec<Term>,
    objects: Vec<Object>,
    graphs: Vec<Term>,
}
#[derive(Clone)]
pub(crate) enum SourceRef {
    Named(Resource),
    Inline { value: V, wot: Option<Resource> },
}
#[derive(Clone)]
struct Mapping {
    name: String,
    sources: Vec<Option<SourceRef>>,
    subjects: Vec<Term>,
    graphs: Vec<Term>,
    combinations: Vec<Combination>,
    base: Option<String>,
}
impl Mapping {
    fn size(&self) -> usize {
        self.sources.len() * self.subjects.len()
    }
}

pub(crate) struct Compiler {
    pub warnings: Vec<String>,
    prefixes: HashMap<String, String>,
    rule_base: String,
    used_names: HashSet<String>,
    pub named_sources: HashMap<String, Vec<Resource>>,
    pub source_definitions: HashMap<String, V>,
    pub named_targets: HashMap<String, Resource>,
    mappings: HashMap<String, Vec<Resource>>,
    tm_ids: Vec<Resource>,
    next_blank: usize,
    pub wot_count: usize,
    triples: Vec<Triple>,
}

pub fn translate(input: &str) -> Result<(String, Vec<String>)> {
    let root = yaml::parse(input)?;
    let mut c = Compiler {
        warnings: Vec::new(),
        prefixes: include_str!("prefixes.txt")
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
        rule_base: String::new(),
        used_names: HashSet::new(),
        named_sources: HashMap::new(),
        source_definitions: HashMap::new(),
        named_targets: HashMap::new(),
        mappings: HashMap::new(),
        tm_ids: Vec::new(),
        next_blank: 0,
        wot_count: 0,
        triples: Vec::new(),
    };
    c.compile(&root)?;
    let mut serializer = TurtleSerializer::new().for_writer(Vec::new());
    for triple in &c.triples {
        serializer
            .serialize_triple(triple.as_ref())
            .map_err(|error| error.to_string())?;
    }
    let bytes = serializer.finish().map_err(|error| error.to_string())?;
    let turtle = String::from_utf8(bytes).map_err(|error| error.to_string())?;
    Ok((turtle, c.warnings))
}

impl Compiler {
    pub fn keys(&mut self, map: &[(String, V)], allowed: &str, context: &str) {
        let groups: Vec<_> = allowed.split('|').collect();
        let mut seen = HashSet::new();
        for (key, _) in map {
            match groups
                .iter()
                .find(|g| g.split_whitespace().any(|s| s == key))
            {
                None => self
                    .warnings
                    .push(format!("unknown key {key:?} in {context}; ignored")),
                Some(group) if !seen.insert(*group) => self.warnings.push(format!(
                    "repeated key {key:?} through a shortcut in {context}; last value used"
                )),
                _ => (),
            }
        }
    }
    pub fn blank(&mut self) -> Resource {
        self.next_blank += 1;
        BlankNode::new_unchecked(format!("b{}", self.next_blank)).into()
    }
    pub fn triple(&mut self, s: &Resource, p: &NamedNode, o: impl Into<RdfTerm>) {
        self.triples.push(Triple::new(s.clone(), p.clone(), o));
    }
    pub fn add(&mut self, s: &Resource, property: &str, o: impl Into<RdfTerm>) {
        self.triple(s, &rml(property), o);
    }
    pub fn class(&mut self, s: &Resource, o: NamedNode) {
        self.triple(s, &rdf::TYPE.into_owned(), o);
    }
    pub fn list<T: Into<RdfTerm>>(&mut self, items: Vec<T>) -> Resource {
        let mut tail = Resource::from(rdf::NIL.into_owned());
        for item in items.into_iter().rev() {
            let node = self.blank();
            self.triple(&node, &rdf::FIRST.into_owned(), item);
            self.triple(&node, &rdf::REST.into_owned(), tail);
            tail = node;
        }
        tail
    }
    pub fn rule(&mut self, name: &str) -> Result<Resource> {
        let mut encoded = String::new();
        for c in name.chars() {
            if c.is_ascii_alphanumeric() || "-._~".contains(c) || iunreserved_unicode(c) {
                encoded.push(c);
            } else {
                for b in c.to_string().bytes() {
                    encoded.push_str(&format!("%{b:02X}"));
                }
            }
        }
        if !self.used_names.insert(encoded.clone()) {
            return Err(format!("duplicate rule name {name:?}"));
        }
        Ok(iri(&format!("{}#{encoded}", self.rule_base)).into())
    }
    fn expanded(&self, s: &str) -> String {
        if let Some((name, tail)) = s.split_once(':') {
            if !tail.starts_with("//") && !tail.starts_with([' ', '\t']) {
                if let Some(namespace) = self.prefixes.get(name) {
                    return format!("{namespace}{tail}");
                }
            }
        }
        s.to_owned()
    }
    pub fn expr(&self, s: &str) -> Result<Expression> {
        expression(&self.expanded(s))
    }
    fn name_iri(&self, s: &str) -> Result<String> {
        let s = s.trim();
        let expanded = self.expanded(s);
        if absolute(&expanded) {
            return Ok(expanded);
        }
        if !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        {
            return Ok(format!("{FUNCTION}{s}"));
        }
        if expanded != s && !expanded.contains(char::is_whitespace) {
            return Ok(expanded);
        }
        Err(format!("invalid function, parameter or return name {s:?}"))
    }
    fn expression_form(&self, value: &V, position: Position) -> Result<Form> {
        match value {
            V::String(s) => {
                let e = if position == Position::Predicate && s == "a" {
                    Expression {
                        property: "constant",
                        text: format!("{RDF}type"),
                    }
                } else if position == Position::Graph && s == "defaultGraph" {
                    Expression {
                        property: "constant",
                        text: format!("{RML}defaultGraph"),
                    }
                } else {
                    self.expr(s)?
                };
                Ok(Form::Value(e, None))
            }
            V::Scalar(s, kind) => Ok(Form::Value(
                Expression {
                    property: "constant",
                    text: s.clone(),
                },
                Some(kind),
            )),
            _ => Err("expected an expression or function".into()),
        }
    }
    fn term(&mut self, value: &V, position: Position) -> Result<Term> {
        let mut kind = Term::position_default(position);
        let mut datatype = None;
        let mut language = None;
        let mut targets = Vec::new();
        let mut conditions = Vec::new();
        let mut gather = None;
        let form;
        let mut explicit_kind = None;
        match value {
            V::Null if matches!(position, Position::Subject | Position::Graph) => {
                kind = TermType::Blank;
                form = Form::Empty;
            }
            V::Map(map) => {
                let mut allowed =
                    "value v|function fn f|parameters pms|return|targets target t".to_owned();
                if !matches!(
                    position,
                    Position::Datatype | Position::Language | Position::Expression
                ) {
                    allowed.push_str("|type");
                }
                if matches!(position, Position::Object | Position::Class) {
                    allowed.push_str("|datatype|language|conditions condition c");
                }
                if matches!(
                    position,
                    Position::Subject | Position::Object | Position::Class
                ) {
                    allowed.push_str("|gather|gatherAs|list|bag|seq|alt|strategy|empty");
                }
                self.keys(map, &allowed, "term");
                explicit_kind = string(map, "type")?.map(TermType::parse).transpose()?;
                let value = get(map, "value v");
                let function = get(map, "function fn f");
                form = match (value, function) {
                    (Some(_), Some(_)) => {
                        return Err("a term cannot have both value and function".into())
                    }
                    (Some(V::Map(f)), None) => Form::Function(self.function(f, false)?),
                    (Some(v), None) => self.expression_form(v, position)?,
                    (None, Some(_)) => Form::Function(self.function(map, false)?),
                    (None, None) => Form::Empty,
                };
                if matches!(position, Position::Object | Position::Class) {
                    let annotation = get(map, "datatype")
                        .map(|v| (v, Position::Datatype))
                        .or_else(|| get(map, "language").map(|v| (v, Position::Language)));
                    self.annotations(annotation, &mut datatype, &mut language)?;
                    if get(map, "datatype").is_some() && get(map, "language").is_some() {
                        return Err("a term cannot have both datatype and language".into());
                    }
                    conditions = self.conditions(get(map, "condition conditions c"))?;
                }
                targets = get(map, "targets target t")
                    .map(|v| self.target_items(v))
                    .transpose()?
                    .unwrap_or_default();
                if matches!(
                    position,
                    Position::Subject | Position::Object | Position::Class
                ) {
                    gather = self.gather(map)?;
                }
            }
            V::String(s)
                if !matches!(
                    position,
                    Position::Datatype | Position::Language | Position::Expression
                ) =>
            {
                let (s, suffix) = split_suffix(s);
                explicit_kind = suffix.map(TermType::parse).transpose()?;
                form = if s.is_empty() && explicit_kind == Some(TermType::Blank) {
                    Form::Empty
                } else {
                    self.expression_form(&V::String(s.to_owned()), position)?
                };
            }
            _ => form = self.expression_form(value, position)?,
        }
        if let Some(gather) = &gather {
            if let Some(t) = explicit_kind {
                if t == TermType::Literal {
                    return Err("a collection or container cannot be a literal".into());
                }
            }
            if matches!(form, Form::Empty) {
                kind = TermType::Blank;
            } else {
                kind = TermType::Iri;
            }
            if gather.members.is_empty() && gather.empty != Some(true) {
                self.warnings
                    .push("collection or container has no member maps".into());
            }
        }
        if datatype.is_some() || language.is_some() || matches!(form, Form::Value(_, Some(_))) {
            kind = TermType::Literal;
        }
        kind = explicit_kind.unwrap_or(kind);
        if (!kind.is_iri() && matches!(position, Position::Predicate | Position::Datatype))
            || (kind == TermType::Literal
                && matches!(position, Position::Subject | Position::Graph))
        {
            return Err("term type is not allowed in this position".into());
        }
        if kind != TermType::Literal && (datatype.is_some() || language.is_some()) {
            return Err("datatype and language require a literal term".into());
        }
        if kind == TermType::Blank && matches!(&form, Form::Value(e, _) if e.property == "constant")
        {
            return Err("a blank node cannot have a constant value".into());
        }
        if matches!(form, Form::Empty) && gather.is_none() && kind != TermType::Blank {
            return Err("term is missing a value, function, or collection".into());
        }
        Ok(Term {
            form,
            kind,
            datatype,
            language,
            targets,
            conditions,
            gather,
        })
    }
    fn annotations(
        &mut self,
        annotation: Option<(&V, Position)>,
        datatype: &mut Option<Box<Term>>,
        language: &mut Option<Box<Term>>,
    ) -> Result<()> {
        if let Some((v, pos)) = annotation {
            let term = Some(Box::new(self.term(v, pos)?));
            if pos == Position::Datatype {
                *datatype = term;
            } else {
                *language = term;
            }
        }
        Ok(())
    }
    fn gather(&mut self, map: &[(String, V)]) -> Result<Option<Gather>> {
        let short: Vec<_> = ["list", "bag", "seq", "alt"]
            .into_iter()
            .filter_map(|k| get(map, k).map(|v| (k, v)))
            .collect();
        let long = get(map, "gather");
        let kind = string(map, "gatherAs")?;
        if short.len() > 1 || (!short.is_empty() && (long.is_some() || kind.is_some())) {
            return Err("conflicting collection or container keys".into());
        }
        let (kind, members) = match (short.first(), long, kind) {
            (Some((kind, members)), None, None) => (*kind, *members),
            (None, Some(members), Some(kind)) => (kind, members),
            (None, None, None) => return Ok(None),
            _ => return Err("gather and gatherAs are required together".into()),
        };
        let kind = match kind {
            "list" => "List",
            "bag" => "Bag",
            "seq" => "Seq",
            "alt" => "Alt",
            _ => return Err(format!("unknown collection or container {kind:?}")),
        };
        let strategy = string(map, "strategy")?.map(str::to_owned);
        if strategy
            .as_deref()
            .is_some_and(|s| !matches!(s, "append" | "cartesianProduct"))
        {
            return Err("invalid gather strategy".into());
        }
        let empty = get(map, "empty")
            .map(|v| match v {
                V::Scalar(s, "boolean") => Ok(s == "true"),
                _ => Err("empty must be a boolean".to_owned()),
            })
            .transpose()?;
        Ok(Some(Gather {
            kind,
            members: self.objects(members, Position::Object, None)?,
            strategy,
            empty,
        }))
    }
    fn function(&mut self, map: &[(String, V)], condition: bool) -> Result<Function> {
        let function = get(map, "function fn f");
        let mut output = string(map, "return")?
            .map(|s| self.name_iri(s))
            .transpose()?;
        let name = match function {
            Some(V::Seq(values)) if values.len() == 2 && output.is_none() => {
                output = Some(self.name_iri(values[1].string()?)?);
                values[0].string()?
            }
            Some(value) => value.string()?,
            None if condition => "equal",
            None => return Err("missing function".into()),
        };
        let equal = condition && name == "equal";
        let name = self.name_iri(if equal { "equals" } else { name })?;
        let mut parameters = Vec::new();
        if let Some(params) = get(map, "parameters pms") {
            for param in params.seq()? {
                let (name, value) = match param {
                    V::Seq(p) if p.len() == 2 => (p[0].string()?, &p[1]),
                    V::Map(p) => {
                        self.keys(p, "parameter pm|value v", "parameter");
                        (
                            required(get(p, "parameter pm"), "parameter")?.string()?,
                            required(get(p, "value v"), "parameter value")?,
                        )
                    }
                    _ => return Err("expected [parameter, value] or a parameter mapping".into()),
                };
                let name = match (equal, name) {
                    (true, "str1") => "param",
                    (true, "str2") => "compared",
                    _ => name,
                };
                parameters.push((self.name_iri(name)?, self.term(value, Position::Object)?));
            }
        }
        Ok(Function {
            name,
            parameters,
            output,
        })
    }
    fn conditions(&mut self, value: Option<&V>) -> Result<Vec<Function>> {
        let Some(v) = value else {
            return Ok(Vec::new());
        };
        let list = if pair(v).is_some() {
            std::slice::from_ref(v)
        } else {
            v.items()
        };
        if list.is_empty() {
            return Err("conditions cannot be empty".into());
        }
        list.iter()
            .map(|cond| match cond {
                V::Map(m) => {
                    self.keys(m, "function fn f|parameters pms|return", "condition");
                    if get(m, "function fn f parameters pms").is_none() {
                        return Err("condition needs parameters or a function".into());
                    }
                    self.function(m, true)
                }
                _ => {
                    let (left, right) =
                        pair(cond).ok_or("expected a condition function or an expression pair")?;
                    Ok(Function {
                        name: format!("{FUNCTION}equals"),
                        parameters: vec![
                            (
                                format!("{FUNCTION}param"),
                                self.term(left, Position::Expression)?,
                            ),
                            (
                                format!("{FUNCTION}compared"),
                                self.term(right, Position::Expression)?,
                            ),
                        ],
                        output: None,
                    })
                }
            })
            .collect()
    }
    pub fn joins(&self, value: Option<&V>) -> Result<Vec<(Expression, Expression)>> {
        let Some(v) = value else {
            return Ok(Vec::new());
        };
        let list = if pair(v).is_some() {
            std::slice::from_ref(v)
        } else {
            v.seq()?
        };
        if list.is_empty() {
            return Err("join conditions cannot be empty".into());
        }
        list.iter()
            .map(|v| {
                let (a, b) = pair(v)
                    .ok_or("join condition must be a [child expression, parent expression] pair")?;
                Ok((self.expr(a.string()?)?, self.expr(b.string()?)?))
            })
            .collect()
    }
    fn objects(
        &mut self,
        value: &V,
        position: Position,
        decoration: Option<&V>,
    ) -> Result<Vec<Object>> {
        value.items().iter().map(|item| {
            let (item, annotation) = match item {
                V::Seq(parts) if parts.len() == 2 => (&parts[0],parts.get(1)),
                V::Seq(_) => return Err("expected [object, datatype or language]".into()),
                _ => (item,None),
            };
            let annotation = annotation.or(decoration);
            if let V::Map(m) = item {
                if let Some(mapping) = get(m,"mapping") {
                    self.keys(m,"mapping|condition conditions c|targets target t","referencing object");
                    if annotation.is_some() || get(m,"value v function f fn type datatype language gather list bag seq alt").is_some() {
                        return Err("referencing object cannot carry a value or term annotation".into());
                    }
                    let mappings = mapping.items().iter().map(|v| v.string().map(str::to_owned)).collect::<Result<Vec<_>>>()?;
                    if mappings.is_empty() { return Err("referencing object needs a mapping name".into()); }
                    return Ok(Object::Reference {
                        mappings,
                        joins: self.joins(get(m,"conditions condition c"))?,
                        targets: get(m,"targets target t").map(|v| self.target_items(v)).transpose()?.unwrap_or_default(),
                    });
                }
            }
            let mut term = self.term(item,position)?;
            if let Some(annotation) = annotation {
                if term.datatype.is_none() && term.language.is_none() {
                    let s = annotation.string()?;
                    let (s,pos) = match s.strip_suffix("~lang") {
                        Some(s) => (s,Position::Language), None => (s,Position::Datatype),
                    };
                    let annotation = Box::new(self.term(&V::String(s.to_owned()),pos)?);
                    if pos == Position::Language { term.language = Some(annotation); }
                    else { term.datatype = Some(annotation); }
                    term.kind = TermType::Literal;
                }
            }
            Ok(Object::Term(Box::new(term)))
        }).collect()
    }
    fn terms(&mut self, value: Option<&V>, position: Position) -> Result<Vec<Term>> {
        value
            .map(|v| v.items().iter().map(|v| self.term(v, position)).collect())
            .unwrap_or_else(|| Ok(Vec::new()))
    }
    fn combination(&mut self, value: &V) -> Result<Vec<Combination>> {
        let (p, i, o, g, conditions, decoration) = match value {
            V::Seq(s) if (2..=3).contains(&s.len()) => {
                (s.first(), None, &s[1], None, None, s.get(2))
            }
            V::Map(m) => {
                self.keys(m,"predicates predicate p|inversepredicates inversepredicate i|objects object o|graphs graph g|conditions condition c","predicate-object combination");
                (
                    get(m, "predicates predicate p"),
                    get(m, "inversepredicates inversepredicate i"),
                    required(get(m, "objects object o"), "objects")?,
                    get(m, "graphs graph g"),
                    get(m, "conditions condition c"),
                    None,
                )
            }
            _ => return Err(
                "expected a predicate-object mapping or [predicate, object, optional annotation]"
                    .into(),
            ),
        };
        let mut predicates = self.terms(p, Position::Predicate)?;
        let mut inverse = self.terms(i, Position::Predicate)?;
        if predicates.is_empty() && inverse.is_empty() {
            return Err("missing predicates and inverse predicates".into());
        }
        let conditions = self.conditions(conditions)?;
        for predicate in predicates.iter_mut().chain(&mut inverse) {
            predicate.conditions = conditions.clone();
        }
        let (class, ordinary): (Vec<_>,Vec<_>) = predicates.into_iter().partition(|p|
            matches!(&p.form,Form::Value(e,_) if e.property == "constant" && e.text == format!("{RDF}type")));
        let graphs = self.terms(g, Position::Graph)?;
        let mut combinations = Vec::new();
        if !class.is_empty() && !ordinary.is_empty() {
            // The object default is chosen for each predicate. Run inverse
            // generation once, using the ordinary object rules.
            combinations.push(Combination {
                predicates: class,
                inverse: Vec::new(),
                objects: self.objects(o, Position::Class, decoration)?,
                graphs: graphs.clone(),
            });
            combinations.push(Combination {
                predicates: ordinary,
                inverse,
                objects: self.objects(o, Position::Object, decoration)?,
                graphs,
            });
        } else {
            let position = if class.is_empty() {
                Position::Object
            } else {
                Position::Class
            };
            let predicates = if class.is_empty() { ordinary } else { class };
            combinations.push(Combination {
                predicates,
                inverse,
                objects: self.objects(o, position, decoration)?,
                graphs,
            });
        }
        Ok(combinations)
    }
    fn mapping(&mut self, name: &str, value: &V, base: Option<&str>) -> Result<Mapping> {
        let map = value
            .map()
            .map_err(|_| format!("mapping {name:?} has no mapping content"))?;
        if map.is_empty() {
            return Err(format!("mapping {name:?} has no content"));
        }
        self.keys(map,"sources source|subjects subject s|predicateobjects predicateobject po|graphs graph g|conditions condition c|base","mapping");
        let sources = match get(map, "sources source") {
            Some(value) => self.resolve_sources(value)?.into_iter().map(Some).collect(),
            None => vec![None],
        };
        let subject_value = get(map, "subjects subject s").unwrap_or(&NULL);
        let mut subjects = self.terms(Some(subject_value), Position::Subject)?;
        if subjects.is_empty() {
            return Err(format!("mapping {name:?} has an empty subjects sequence"));
        }
        let conditions = self.conditions(get(map, "conditions condition c"))?;
        for term in &mut subjects {
            term.conditions = conditions.clone();
        }
        let graphs = self.terms(get(map, "graphs graph g"), Position::Graph)?;
        let mut combinations = Vec::new();
        if let Some(v) = get(map, "predicateobjects predicateobject po") {
            for po in v.seq()? {
                combinations.extend(self.combination(po)?);
            }
        }
        let base = string(map, "base")?.or(base).map(str::to_owned);
        if base.as_deref().is_some_and(|s| !absolute(s)) {
            return Err("base must be an absolute IRI".into());
        }
        if sources.iter().all(Option::is_none)
            && (subjects.iter().chain(&graphs).any(Term::uses_data)
                || combinations.iter().any(|po| {
                    po.predicates
                        .iter()
                        .chain(&po.inverse)
                        .chain(&po.graphs)
                        .any(Term::uses_data)
                        || po.objects.iter().any(Object::uses_data)
                }))
        {
            self.warnings
                .push(format!("mapping {name:?} uses references without a source"));
        }
        Ok(Mapping {
            name: name.to_owned(),
            sources,
            subjects,
            graphs,
            combinations,
            base,
        })
    }
    fn compile(&mut self, root: &V) -> Result<()> {
        let empty = Vec::new();
        let root = if *root == V::Null {
            &empty
        } else {
            root.map()?
        };
        self.keys(root,"base|ruleBase|prefixes|sources source|targets target t|mappings mapping m|authors author a","document");
        let base = string(root, "base")?;
        if base.is_some_and(|s| !absolute(s)) {
            return Err("base must be an absolute IRI".into());
        }
        if let Some(s) = string(root, "ruleBase")? {
            if !absolute(s) {
                return Err("ruleBase must be an absolute IRI".into());
            }
            self.rule_base = s.split('#').next().unwrap().to_owned();
        }
        if let Some(prefixes) = get(root, "prefixes").filter(|p| **p != V::Null) {
            for (name, value) in prefixes.map()? {
                if !prefix_name(name) {
                    return Err(format!("invalid prefix name {name:?}"));
                }
                let namespace = value.string()?;
                if namespace
                    .chars()
                    .any(|c| c <= ' ' || "<>\"{}|^\x60\\".contains(c))
                {
                    return Err(format!("invalid namespace for prefix {name:?}"));
                }
                self.prefixes.insert(name.clone(), namespace.to_owned());
            }
        }
        self.define_sources(get(root, "sources source"))?;
        self.define_targets(get(root, "targets target t"))?;
        let mut mappings = Vec::new();
        if let Some(value) = get(root, "mappings mapping m").filter(|v| **v != V::Null) {
            for (name, v) in value.map()? {
                let mapping = self
                    .mapping(name, v, base)
                    .map_err(|e| format!("mapping {name:?}: {e}"))?;
                let ids = self.mapping_ids(name, mapping.size())?;
                self.mappings.insert(name.clone(), ids);
                mappings.push(mapping);
            }
        }
        if mappings.is_empty() {
            self.warnings.push("document has no mappings".into());
        }
        for mapping in &mappings {
            let ids = self.mappings[&mapping.name].clone();
            self.emit_mapping(mapping, &ids)
                .map_err(|e| format!("mapping {:?}: {e}", mapping.name))?;
        }
        for mapping in &mappings {
            self.inverses(mapping, &mappings)
                .map_err(|e| format!("inverse of {:?}: {e}", mapping.name))?;
        }
        if let Some(authors) = get(root, "authors author a") {
            self.authors(authors)?;
        }
        Ok(())
    }
    fn mapping_ids(&mut self, name: &str, count: usize) -> Result<Vec<Resource>> {
        (0..count)
            .map(|i| {
                let local = if count == 1 {
                    name.to_owned()
                } else {
                    format!("{name}_{i}")
                };
                self.rule(&local)
            })
            .collect()
    }
    fn emit_mapping(&mut self, mapping: &Mapping, ids: &[Resource]) -> Result<()> {
        let base = mapping.base.as_deref();
        for (i, (source, subject)) in mapping
            .sources
            .iter()
            .flat_map(|s| mapping.subjects.iter().map(move |t| (s, t)))
            .enumerate()
        {
            let id = &ids[i];
            self.tm_ids.push(id.clone());
            self.class(id, rml("TriplesMap"));
            if let Some(base) = base {
                self.add(id, "baseIRI", iri(base));
            }
            if let Some(source) = source {
                let node = self.emit_source_ref(source)?;
                self.add(id, "logicalSource", node);
            }
            let node = self.emit_term(subject, Position::Subject, base)?;
            self.add(id, "subjectMap", node.clone());
            self.emit_graphs(&node, &mapping.graphs, base)?;
            for po in &mapping.combinations {
                if po.predicates.is_empty() {
                    continue;
                }
                let pom = self.blank();
                self.add(id, "predicateObjectMap", pom.clone());
                for predicate in &po.predicates {
                    let node = self.emit_term(predicate, Position::Predicate, base)?;
                    self.add(&pom, "predicateMap", node);
                }
                for object in &po.objects {
                    for node in self.emit_object(object, base)? {
                        self.add(&pom, "objectMap", node);
                    }
                }
                self.emit_graphs(&pom, &po.graphs, base)?;
            }
        }
        Ok(())
    }
    fn inverses(&mut self, mapping: &Mapping, all: &[Mapping]) -> Result<()> {
        let mut index = 0;
        for po in &mapping.combinations {
            if po.inverse.is_empty() {
                continue;
            }
            if mapping
                .subjects
                .iter()
                .chain(&mapping.graphs)
                .chain(&po.graphs)
                .any(Term::is_anonymous)
            {
                return Err("inverse predicate cannot use an anonymous subject or graph".into());
            }
            for object in &po.objects {
                let name = format!("{}_inverse_{index}", mapping.name);
                index += 1;
                match object {
                    Object::Term(term) => {
                        if term.kind == TermType::Literal || term.is_anonymous() {
                            return Err(
                                "inverse predicate requires a non-literal object with a value"
                                    .into(),
                            );
                        }
                        let mut subject = (**term).clone();
                        subject
                            .conditions
                            .extend(mapping.subjects[0].conditions.clone());
                        subject.conditions.extend(po.inverse[0].conditions.clone());
                        let predicates = po
                            .inverse
                            .iter()
                            .cloned()
                            .map(|mut p| {
                                p.conditions.clear();
                                p
                            })
                            .collect();
                        let objects = mapping
                            .subjects
                            .iter()
                            .cloned()
                            .map(|mut t| {
                                t.conditions.clear();
                                Object::Term(Box::new(t))
                            })
                            .collect();
                        let inverse = Mapping {
                            name: name.clone(),
                            sources: mapping.sources.clone(),
                            subjects: vec![subject],
                            graphs: mapping.graphs.clone(),
                            combinations: vec![Combination {
                                predicates,
                                inverse: Vec::new(),
                                objects,
                                graphs: po.graphs.clone(),
                            }],
                            base: mapping.base.clone(),
                        };
                        let ids = self.mapping_ids(&name, inverse.size())?;
                        self.emit_mapping(&inverse, &ids)?;
                    }
                    Object::Reference {
                        mappings,
                        joins,
                        targets,
                    } => {
                        if !mapping.subjects[0].conditions.is_empty()
                            || !po.inverse[0].conditions.is_empty()
                        {
                            return Err("conditions on a mapping or combination with an inverse referencing object are unsupported by the specification".into());
                        }
                        if po
                            .inverse
                            .iter()
                            .chain(&mapping.graphs)
                            .chain(&po.graphs)
                            .any(|t| !t.constant())
                        {
                            return Err("inverse predicates and graphs of a referencing object must be constant".into());
                        }
                        let parents = mappings
                            .iter()
                            .map(|name| {
                                all.iter()
                                    .find(|m| &m.name == name)
                                    .ok_or_else(|| format!("undefined mapping {name:?}"))
                            })
                            .collect::<Result<Vec<_>>>()?;
                        if parents
                            .iter()
                            .flat_map(|m| &m.subjects)
                            .any(Term::is_anonymous)
                        {
                            return Err(
                                "inverse predicate cannot use an anonymous parent subject".into()
                            );
                        }
                        let ids =
                            self.mapping_ids(&name, parents.iter().map(|m| m.size()).sum())?;
                        let mut offset = 0;
                        for parent in parents {
                            let inverse = Mapping {
                                name: name.clone(),
                                sources: parent.sources.clone(),
                                subjects: parent.subjects.clone(),
                                graphs: resolved_constants(
                                    &mapping.graphs,
                                    mapping.base.as_deref(),
                                ),
                                base: parent.base.clone(),
                                combinations: vec![Combination {
                                    predicates: resolved_constants(
                                        &po.inverse,
                                        mapping.base.as_deref(),
                                    ),
                                    inverse: Vec::new(),
                                    graphs: resolved_constants(&po.graphs, mapping.base.as_deref()),
                                    objects: vec![Object::Reference {
                                        mappings: vec![mapping.name.clone()],
                                        joins: joins
                                            .iter()
                                            .map(|(a, b)| (b.clone(), a.clone()))
                                            .collect(),
                                        targets: targets.clone(),
                                    }],
                                }],
                            };
                            let end = offset + inverse.size();
                            self.emit_mapping(&inverse, &ids[offset..end])?;
                            offset = end;
                        }
                    }
                }
            }
        }
        Ok(())
    }
    fn emit_graphs(
        &mut self,
        parent: &Resource,
        graphs: &[Term],
        base: Option<&str>,
    ) -> Result<()> {
        for graph in graphs {
            let node = self.emit_term(graph, Position::Graph, base)?;
            self.add(parent, "graphMap", node);
        }
        Ok(())
    }
    fn emit_object(&mut self, object: &Object, base: Option<&str>) -> Result<Vec<Resource>> {
        match object {
            Object::Term(term) => Ok(vec![self.emit_term(term, Position::Object, base)?]),
            Object::Reference {
                mappings,
                joins,
                targets,
            } => {
                let mut nodes = Vec::new();
                for mapping in mappings {
                    let ids = self
                        .mappings
                        .get(mapping)
                        .ok_or_else(|| format!("undefined mapping {mapping:?}"))?
                        .clone();
                    for id in ids {
                        let node = self.blank();
                        self.class(&node, rml("RefObjectMap"));
                        self.add(&node, "parentTriplesMap", id);
                        self.emit_joins(&node, joins);
                        self.emit_target_refs(&node, targets)?;
                        nodes.push(node);
                    }
                }
                Ok(nodes)
            }
        }
    }
    pub fn emit_joins(&mut self, parent: &Resource, joins: &[(Expression, Expression)]) {
        for (child, parent_expr) in joins {
            let join = self.blank();
            self.add(parent, "joinCondition", join.clone());
            for (position, expression) in [("childMap", child), ("parentMap", parent_expr)] {
                let node = self.blank();
                self.add(&join, position, node.clone());
                self.add(&node, expression.property, lit(&expression.text));
            }
        }
    }
    fn emit_term(&mut self, term: &Term, pos: Position, base: Option<&str>) -> Result<Resource> {
        let node = self.blank();
        self.emit_term_value(&node, term, base)?;
        if let Some(gather) = &term.gather {
            let mut members = Vec::new();
            for member in &gather.members {
                members.extend(self.emit_object(member, base)?);
            }
            let list = self.list(members);
            self.add(&node, "gather", list);
            self.add(&node, "gatherAs", iri(&format!("{RDF}{}", gather.kind)));
            if let Some(strategy) = &gather.strategy {
                self.add(&node, "strategy", rml(strategy));
            }
            if let Some(empty) = gather.empty {
                self.add(&node, "allowEmptyListAndContainer", Literal::from(empty));
            }
        }
        let inferred = match &term.form {
            Form::Empty if term.gather.is_some() => TermType::Blank,
            Form::Value(e, _) if e.property == "constant" => {
                if term.kind.is_iri() {
                    TermType::Iri
                } else {
                    TermType::Literal
                }
            }
            _ if matches!(
                pos,
                Position::Subject | Position::Graph | Position::Predicate | Position::Datatype
            ) =>
            {
                TermType::Iri
            }
            _ if term.gather.is_some() => TermType::Iri,
            _ if term.datatype.is_some() || term.language.is_some() => TermType::Literal,
            Form::Value(e, _) if e.property == "template" => TermType::Iri,
            _ => TermType::Literal,
        };
        if term.kind != inferred {
            self.add(&node, "termType", rml(term.kind.name()));
        }
        for (property, annotation, position) in [
            ("datatypeMap", &term.datatype, Position::Datatype),
            ("languageMap", &term.language, Position::Language),
        ] {
            if let Some(annotation) = annotation {
                let value = self.emit_term(annotation, position, base)?;
                self.add(&node, property, value);
            }
        }
        self.emit_target_refs(&node, &term.targets)?;
        for condition in &term.conditions {
            let map = self.blank();
            self.add(&node, "condition", map.clone());
            self.emit_function(&map, condition, base)?;
        }
        Ok(node)
    }
    fn emit_term_value(&mut self, node: &Resource, term: &Term, base: Option<&str>) -> Result<()> {
        if let Form::Value(value, _) = &term.form {
            if value.property == "constant" {
                if let Some(annotation) = term.datatype.as_ref().or(term.language.as_ref()) {
                    if let Form::Value(tag, _) = &annotation.form {
                        if tag.property == "constant" {
                            let literal = if term.datatype.is_some() {
                                typed(&value.text, &resolve_iri(base, &tag.text))
                            } else {
                                Literal::new_language_tagged_literal(&value.text, &tag.text)
                                    .map_err(|_| format!("invalid language tag {:?}", tag.text))?
                            };
                            self.add(node, "constant", literal);
                            return Ok(());
                        }
                    }
                    // A constant RDF term bypasses Core's term generation rules.
                    // A fixed template lets a dynamic annotation participate.
                    let mut template = String::new();
                    template_escape(&mut template, &value.text);
                    self.add(node, "template", lit(&template));
                    return Ok(());
                }
            }
        }
        self.emit_form(node, &term.form, term.kind, base)
    }
    fn emit_form(
        &mut self,
        node: &Resource,
        form: &Form,
        kind: TermType,
        base: Option<&str>,
    ) -> Result<()> {
        match form {
            Form::Empty => Ok(()),
            Form::Function(function) => self.emit_function(node, function, base),
            Form::Value(e, datatype) => {
                let value = if e.property != "constant" {
                    RdfTerm::from(lit(&e.text))
                } else if kind.is_iri() {
                    iri(&resolve_iri(base, &e.text)).into()
                } else if let Some(datatype) = datatype {
                    typed(&e.text, &format!("{XSD}{datatype}")).into()
                } else {
                    lit(&e.text).into()
                };
                self.add(node, e.property, value);
                Ok(())
            }
        }
    }
    fn emit_function(
        &mut self,
        node: &Resource,
        function: &Function,
        base: Option<&str>,
    ) -> Result<()> {
        let execution = self.blank();
        self.add(node, "functionExecution", execution.clone());
        let function_map = self.blank();
        self.add(
            &function_map,
            "constant",
            iri(&resolve_iri(base, &function.name)),
        );
        self.add(&execution, "functionMap", function_map);
        for (parameter, value) in &function.parameters {
            let input = self.blank();
            let parameter_map = self.blank();
            self.add(
                &parameter_map,
                "constant",
                iri(&resolve_iri(base, parameter)),
            );
            self.add(&input, "parameterMap", parameter_map);
            let value = self.emit_term(value, Position::Object, base)?;
            self.add(&input, "inputValueMap", value);
            self.add(&execution, "input", input);
        }
        if let Some(output) = &function.output {
            let map = self.blank();
            self.add(&map, "constant", iri(&resolve_iri(base, output)));
            self.add(node, "returnMap", map);
        }
        Ok(())
    }
    pub fn field_value(&mut self, node: &Resource, value: &V) -> Result<()> {
        let form = match value {
            V::Map(m) => Form::Function(self.function(m, false)?),
            _ => self.expression_form(value, Position::Expression)?,
        };
        self.emit_form(node, &form, TermType::Literal, None)
    }
    pub fn field_function(&mut self, node: &Resource, map: &[(String, V)]) -> Result<()> {
        let f = self.function(map, false)?;
        self.emit_function(node, &f, None)
    }
    fn authors(&mut self, authors: &V) -> Result<()> {
        if authors.items().is_empty() {
            return Ok(());
        }
        let rules = self.rule("rules")?;
        self.class(&rules, iri(&format!("{VOID}Dataset")));
        for id in self.tm_ids.clone() {
            self.triple(&rules, &iri(&format!("{VOID}exampleResource")), id);
        }
        for author in authors.items() {
            let author = match author {
                V::Map(map) => {
                    self.keys(map, "name|email|website", "author");
                    self.author(
                        string(map, "name")?,
                        string(map, "email")?,
                        string(map, "website")?,
                    )?
                }
                V::String(s) if absolute(s.trim()) => Resource::from(iri(s.trim())),
                V::String(s) => {
                    let mut s = s.trim();
                    let website =
                        s.strip_suffix(')')
                            .and_then(|v| v.rsplit_once('('))
                            .map(|(name, site)| {
                                s = name.trim_end();
                                site
                            });
                    let email = s.strip_suffix('>').and_then(|v| v.rsplit_once('<')).map(
                        |(name, email)| {
                            s = name.trim_end();
                            email
                        },
                    );
                    if s.is_empty() || s.contains(['<', '>', '(', ')']) || s.contains("$(") {
                        return Err("invalid author shortcut".into());
                    }
                    self.author(Some(s), email, website)?
                }
                _ => return Err("invalid author description".into()),
            };
            self.triple(&rules, &iri("http://purl.org/dc/terms/contributor"), author);
        }
        Ok(())
    }
    fn author(
        &mut self,
        name: Option<&str>,
        email: Option<&str>,
        website: Option<&str>,
    ) -> Result<Resource> {
        if name.is_none() && email.is_none() && website.is_none() {
            return Err("empty author description".into());
        }
        if website.is_some_and(|s| !absolute(s)) {
            return Err("author website must be an absolute IRI".into());
        }
        let node = self.blank();
        self.class(&node, iri(&format!("{FOAF}Person")));
        if let Some(name) = name {
            self.triple(
                &node,
                &iri("http://www.w3.org/2000/01/rdf-schema#label"),
                lit(name),
            );
        }
        if let Some(email) = email {
            self.triple(
                &node,
                &iri(&format!("{FOAF}mbox")),
                iri(&format!("mailto:{email}")),
            );
        }
        if let Some(site) = website {
            self.triple(&node, &iri(&format!("{FOAF}homepage")), iri(site));
        }
        Ok(node)
    }
}

fn resolved_constants(terms: &[Term], base: Option<&str>) -> Vec<Term> {
    terms
        .iter()
        .cloned()
        .map(|mut term| {
            if let Form::Value(e, _) = &mut term.form {
                e.text = resolve_iri(base, &e.text);
            }
            term
        })
        .collect()
}
fn pair(value: &V) -> Option<(&V, &V)> {
    match value {
        V::Seq(items) if items.len() == 2 && items.iter().all(|v| matches!(v, V::String(_))) => {
            Some((&items[0], &items[1]))
        }
        _ => None,
    }
}
fn iunreserved_unicode(c: char) -> bool {
    let n = c as u32;
    matches!(n,0xA0..=0xD7FF | 0xF900..=0xFDCF | 0xFDF0..=0xFFEF)
        || ((0x10000..=0xEFFFD).contains(&n)
            && n & 0xFFFF <= 0xFFFD
            && !(0xE0000..=0xE0FFF).contains(&n))
}

// RML resolves generated relative values by concatenation. Rule identifiers
// use fragment replacement instead, as specified by YARRRML.
fn resolve_iri(base: Option<&str>, reference: &str) -> String {
    if absolute(reference) {
        reference.to_owned()
    } else {
        format!("{}{reference}", base.unwrap_or("http://example.org/"))
    }
}
