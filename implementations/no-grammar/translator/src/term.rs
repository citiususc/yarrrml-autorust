use crate::*;
use yaml::{ScalarKind, required};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Position {
    Subject,
    Predicate,
    Object,
    TypeObject,
    Graph,
    Datatype,
    Language,
    Field,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Iri,
    Blank,
    Literal,
    UnsafeIri,
    Uri,
    UnsafeUri,
}

impl Kind {
    fn parse(value: &str) -> Result<Self> {
        match value {
            "iri" => Ok(Self::Iri),
            "blank" => Ok(Self::Blank),
            "literal" => Ok(Self::Literal),
            "unsafeiri" => Ok(Self::UnsafeIri),
            "uri" => Ok(Self::Uri),
            "unsafeuri" => Ok(Self::UnsafeUri),
            _ => error(format!("unknown term type {value:?}")),
        }
    }

    fn rml(self) -> &'static str {
        match self {
            Self::Iri => "IRI",
            Self::Blank => "BlankNode",
            Self::Literal => "Literal",
            Self::UnsafeIri => "UnsafeIRI",
            Self::Uri => "URI",
            Self::UnsafeUri => "UnsafeURI",
        }
    }

    pub(crate) fn is_iri(self) -> bool {
        !matches!(self, Self::Blank | Self::Literal)
    }
}

#[derive(Clone)]
enum Expression {
    Constant(String, ScalarKind),
    Reference(String),
    Template(String),
    Function(Map),
}

#[derive(Clone)]
pub(crate) struct Term {
    expression: Option<Expression>,
    kind: Kind,
    gather: Option<(String, Vec<Term>)>,
    modifiers: Map,
    pub(crate) parents: Vec<String>,
}

impl Term {
    pub(crate) fn literal(&self) -> bool {
        self.kind == Kind::Literal
    }

    pub(crate) fn anonymous(&self) -> bool {
        self.expression.is_none() && self.parents.is_empty()
    }

    pub(crate) fn constant(&self) -> bool {
        matches!(self.expression, Some(Expression::Constant(..))) && self.gather.is_none()
    }

    pub(crate) fn rdf_type(&self) -> bool {
        matches!(&self.expression, Some(Expression::Constant(value, _)) if value == &format!("{RDF}type"))
    }

    pub(crate) fn inverse_subject(&self) -> Self {
        let mut term = self.clone();
        term.modifiers
            .retain(|(key, _)| !matches!(key.as_str(), "language" | "datatype" | "conditions"));
        term
    }

    pub(crate) fn conditions(&self) -> Option<&Value> {
        get(&self.modifiers, "conditions")
    }
}

impl Translator {
    fn expression(&mut self, value: &Value, position: Position) -> Result<Expression> {
        match value {
            Value::Scalar(text, ScalarKind::String) => {
                if position == Position::Predicate && text == "a" {
                    return Ok(Expression::Constant(
                        format!("{RDF}type"),
                        ScalarKind::String,
                    ));
                }
                if position == Position::Graph && text == "defaultGraph" {
                    return Ok(Expression::Constant(
                        format!("{RML}defaultGraph"),
                        ScalarKind::String,
                    ));
                }
                let prefix = text.split_once(':').and_then(|(prefix, local)| {
                    if local.starts_with("//") || local.starts_with(' ') {
                        return None;
                    }
                    self.prefixes
                        .get(prefix)
                        .map(|namespace| (prefix.len() + 1, namespace.as_str()))
                });
                parse_expression(text, prefix)
            }
            Value::Scalar(text, kind) => Ok(Expression::Constant(text.clone(), *kind)),
            Value::Map(_) => {
                let function = self.keys(
                    value,
                    "function expression",
                    &["function", "parameters", "return"],
                )?;
                required(&function, "function")?;
                Ok(Expression::Function(function))
            }
            _ => error("expected an expression"),
        }
    }

    pub(crate) fn term(
        &mut self,
        value: &Value,
        position: Position,
        shorthand: Option<&Value>,
    ) -> Result<Term> {
        let mut map = match value {
            Value::Map(_) => self.keys(
                value,
                "term",
                &[
                    "value",
                    "type",
                    "function",
                    "parameters",
                    "return",
                    "datatype",
                    "language",
                    "targets",
                    "conditions",
                    "mapping",
                    "gather",
                    "gatherAs",
                    "strategy",
                    "empty",
                    "list",
                    "bag",
                    "seq",
                    "alt",
                ],
            )?,
            Value::Null => Vec::new(),
            _ => vec![("value".into(), value.clone())],
        };
        if let Some(short) = shorthand {
            let (key, value) = match short.as_str().and_then(|value| value.strip_suffix("~lang")) {
                Some(language) => ("language", Value::string(language)),
                None => ("datatype", short.clone()),
            };
            if get(&map, key).is_none() {
                map.push((key.into(), value));
            }
        }
        let collection_keys = ["list", "bag", "seq", "alt"]
            .into_iter()
            .filter_map(|kind| get(&map, kind).map(|value| (kind, value)))
            .collect::<Vec<_>>();
        let gather = match collection_keys.as_slice() {
            [] if get(&map, "gather").is_some() || get(&map, "gatherAs").is_some() => Some((
                required(&map, "gatherAs")?.text("gatherAs")?,
                required(&map, "gather")?,
            )),
            [] => None,
            [pair] if get(&map, "gather").is_none() && get(&map, "gatherAs").is_none() => {
                Some(*pair)
            }
            _ => return error("multiple collection descriptions in one term"),
        };
        let gather = if let Some((kind, members)) = gather {
            if !matches!(
                position,
                Position::Subject | Position::Object | Position::TypeObject
            ) {
                return error("collection is only allowed in subject and object positions");
            }
            let class = match kind {
                "list" => "List",
                "bag" => "Bag",
                "seq" => "Seq",
                "alt" => "Alt",
                _ => return error(format!("unknown collection kind {kind:?}")),
            };
            Some((class.into(), self.objects(members, Position::Object, None)?))
        } else {
            if get(&map, "strategy").is_some() || get(&map, "empty").is_some() {
                return error("strategy and empty require a collection");
            }
            None
        };

        let parents = match get(&map, "mapping") {
            Some(mappings) if matches!(position, Position::Object | Position::TypeObject) => {
                names(mappings, "parent mapping")?
            }
            Some(_) => return error("mapping reference is only allowed for objects"),
            None => Vec::new(),
        };

        let mut suffix = None;
        let expression =
            if let Some(value) = get(&map, "value").filter(|value| **value != Value::Null) {
                if get(&map, "function").is_some() {
                    return error("a term cannot have both value and function");
                }
                let replacement;
                let value =
                    if let Some((head, tail)) = value.as_str().and_then(|s| s.rsplit_once('~')) {
                        if let Ok(kind) = Kind::parse(tail) {
                            suffix = Some(kind);
                            if !head.is_empty() {
                                replacement = Value::string(head);
                                Some(&replacement)
                            } else {
                                None
                            }
                        } else {
                            Some(value)
                        }
                    } else {
                        Some(value)
                    };
                value
                    .map(|value| self.expression(value, position))
                    .transpose()?
            } else if get(&map, "function").is_some() {
                Some(Expression::Function(map.clone()))
            } else {
                if get(&map, "parameters").is_some() || get(&map, "return").is_some() {
                    return error("parameters and return require a function");
                }
                None
            };
        let explicit = property(&map, "type")?.map(Kind::parse).transpose()?;
        if explicit.is_some() && suffix.is_some() && explicit != suffix {
            return error("conflicting term types");
        }
        let datatype = get(&map, "datatype").is_some();
        let language = get(&map, "language").is_some();
        if datatype && language {
            return error("an object cannot have both datatype and language");
        }
        let kind = explicit.or(suffix).unwrap_or_else(|| {
            if datatype || language {
                Kind::Literal
            } else if expression.is_none()
                && (gather.is_some() || matches!(position, Position::Graph | Position::Subject))
            {
                Kind::Blank
            } else if gather.is_some()
                || matches!(
                    position,
                    Position::Graph
                        | Position::Subject
                        | Position::Predicate
                        | Position::Datatype
                        | Position::TypeObject
                )
            {
                Kind::Iri
            } else {
                Kind::Literal
            }
        });
        if !parents.is_empty()
            && (expression.is_some()
                || gather.is_some()
                || explicit.is_some()
                || datatype
                || language)
        {
            return error("mapping reference cannot also define a value, collection, or term type");
        }
        if (datatype || language)
            && (kind != Kind::Literal
                || !matches!(position, Position::Object | Position::TypeObject))
        {
            return error("datatype and language require a literal object");
        }
        if (matches!(position, Position::Subject | Position::Graph) || gather.is_some())
            && kind == Kind::Literal
            || matches!(position, Position::Predicate | Position::Datatype) && !kind.is_iri()
            || matches!(position, Position::Language | Position::Field) && kind != Kind::Literal
        {
            return error(format!(
                "term type {} is invalid in this position",
                kind.rml()
            ));
        }
        if kind == Kind::Blank && matches!(expression, Some(Expression::Constant(..))) {
            return error("blank node cannot have a constant value");
        }
        if expression.is_none() && gather.is_none() && parents.is_empty() && kind != Kind::Blank {
            return error("term requires a value or function");
        }
        if expression.is_none() && !parents.is_empty() {
            join_pairs(get(&map, "conditions"))?;
        }
        Ok(Term {
            expression,
            kind,
            gather,
            modifiers: map,
            parents,
        })
    }

    pub(crate) fn objects(
        &mut self,
        value: &Value,
        position: Position,
        default: Option<&Value>,
    ) -> Result<Vec<Term>> {
        let mut objects = Vec::new();
        for object in value.items() {
            let term = if let Value::List(pair) = object {
                let [value, decoration] = pair.as_slice() else {
                    return error("object shorthand requires a value and datatype or language");
                };
                self.term(value, position, Some(decoration))?
            } else {
                self.term(object, position, default)?
            };
            if term.parents.len() > 1 {
                for parent in &term.parents {
                    let mut reference = term.clone();
                    reference.parents = vec![parent.clone()];
                    objects.push(reference);
                }
            } else {
                objects.push(term);
            }
        }
        Ok(objects)
    }

    pub(crate) fn resolve_constant_terms(&self, terms: &[Term]) -> Result<Vec<Term>> {
        terms
            .iter()
            .map(|term| {
                let mut term = term.clone();
                if term.kind.is_iri()
                    && let Some(Expression::Constant(value, _)) = &mut term.expression
                {
                    *value = self.generated_iri_value(value)?;
                }
                Ok(term)
            })
            .collect()
    }

    pub(crate) fn term_map(&mut self, term: &Term, position: Position) -> Result<String> {
        let node = self.node();
        let decorated = self.emit_term_expression(&node, term)?;
        if let Some((class, members)) = &term.gather {
            let mut maps = Vec::new();
            for member in members {
                maps.extend(self.object_maps(member)?);
            }
            if maps.is_empty() {
                self.warn("RML-CC requires at least one member map in a collection");
            }
            let list = self.list(maps.into_iter());
            self.rml(&node, "gather", &list);
            self.rml(&node, "gatherAs", &iri(&format!("{RDF}{class}")));
            match property(&term.modifiers, "strategy")? {
                None | Some("append") => {}
                Some("cartesianProduct") => {
                    self.rml(&node, "strategy", &vocabulary("cartesianProduct"))
                }
                Some(strategy) => return error(format!("unknown gather strategy {strategy:?}")),
            }
            if let Some(empty) = get(&term.modifiers, "empty")
                && empty.truth("empty")?
            {
                self.rml(&node, "allowEmptyListAndContainer", "true");
            }
        }

        let expression = &term.expression;
        let needs_type = match term.kind {
            Kind::Blank => term.gather.is_none() || expression.is_some(),
            Kind::Literal => {
                matches!(expression, Some(Expression::Template(_)))
                    && get(&term.modifiers, "datatype").is_none()
                    && get(&term.modifiers, "language").is_none()
            }
            Kind::Iri => {
                matches!(position, Position::Object | Position::TypeObject)
                    && matches!(
                        expression,
                        Some(Expression::Reference(_) | Expression::Function(_))
                    )
            }
            _ => !matches!(expression, Some(Expression::Constant(..))),
        };
        if needs_type {
            self.rml(&node, "termType", &vocabulary(term.kind.rml()));
        }
        for (key, position, predicate) in [
            ("datatype", Position::Datatype, "datatypeMap"),
            ("language", Position::Language, "languageMap"),
        ] {
            if let Some(value) = get(&term.modifiers, key).filter(|_| !decorated) {
                let term = self.term(value, position, None)?;
                let expression = self.term_map(&term, position)?;
                self.rml(&node, predicate, &expression);
            }
        }
        self.add_conditions(&node, term.conditions())?;
        self.add_targets(&node, get(&term.modifiers, "targets"))?;
        Ok(node)
    }

    pub(crate) fn object_maps(&mut self, object: &Term) -> Result<Vec<String>> {
        if object.parents.is_empty() {
            return Ok(vec![self.term_map(object, Position::Object)?]);
        }
        self.ref_maps(
            &object.parents,
            object.conditions(),
            false,
            get(&object.modifiers, "targets"),
        )
    }

    pub(crate) fn ref_maps(
        &mut self,
        parents: &[String],
        conditions: Option<&Value>,
        swap: bool,
        targets: Option<&Value>,
    ) -> Result<Vec<String>> {
        let mut maps = Vec::new();
        for parent in parents {
            let ids = self
                .mapping_ids
                .get(parent)
                .ok_or_else(|| format!("undefined mapping {parent:?}"))?
                .clone();
            for parent_id in ids {
                let node = self.node();
                self.class(&node, &format!("{RML}RefObjectMap"));
                self.rml(&node, "parentTriplesMap", &parent_id);
                self.add_joins(&node, conditions, swap)?;
                self.add_targets(&node, targets)?;
                maps.push(node);
            }
        }
        Ok(maps)
    }

    pub(crate) fn add_joins(
        &mut self,
        node: &str,
        conditions: Option<&Value>,
        swap: bool,
    ) -> Result<()> {
        for (child, parent) in join_pairs(conditions)? {
            let (child, parent) = if swap {
                (parent, child)
            } else {
                (child, parent)
            };
            let join = self.node();
            for (predicate, value) in [("childMap", child), ("parentMap", parent)] {
                let expression = self.expression(value, Position::Field)?;
                let map = self.node();
                self.emit_expression(&map, &expression, Kind::Literal)?;
                self.rml(&join, predicate, &map);
            }
            self.rml(node, "joinCondition", &join);
        }
        Ok(())
    }

    fn emit_term_expression(&mut self, node: &str, term: &Term) -> Result<bool> {
        let Some(expression) = &term.expression else {
            return Ok(false);
        };
        let decoration = get(&term.modifiers, "datatype")
            .map(|value| (Position::Datatype, value))
            .or_else(|| get(&term.modifiers, "language").map(|value| (Position::Language, value)));
        if let (Some((position, decoration)), Expression::Constant(value, _)) =
            (decoration, expression)
        {
            let modifier = self.term(decoration, position, None)?;
            // RML returns a constant term unchanged, so fold a static decoration into the term.
            if modifier.modifiers.iter().all(|(key, _)| key == "value")
                && let Some(Expression::Constant(text, _)) = &modifier.expression
            {
                let suffix = if position == Position::Datatype {
                    format!("^^{}", self.generated_iri(text)?)
                } else {
                    let tag = oxilangtag::LanguageTag::parse(text.as_str())
                        .map_err(|error| format!("invalid language tag {text:?}: {error}"))?;
                    format!("@{}", tag.as_str())
                };
                self.rml(node, "constant", &format!("{}{suffix}", literal(value)));
                return Ok(true);
            }
            // A function-valued term can combine a fixed lexical form with a dynamic map.
            let execution = self.node();
            self.function_name(&execution, "functionMap", &Value::string("IF"))?;
            for (parameter, constant) in [
                ("boolParam", format!("\"true\"^^<{XSD}boolean>")),
                ("thenValue", literal(value)),
                ("elseValue", literal(value)),
            ] {
                let input = self.node();
                let input_value = self.node();
                self.function_name(&input, "parameterMap", &Value::string(parameter))?;
                self.rml(&input_value, "constant", &constant);
                self.rml(&input, "inputValueMap", &input_value);
                self.rml(&execution, "input", &input);
            }
            self.rml(node, "functionExecution", &execution);
            return Ok(false);
        }
        self.emit_expression(node, expression, term.kind)?;
        Ok(false)
    }

    fn generated_iri(&self, value: &str) -> Result<String> {
        Ok(iri(&self.generated_iri_value(value)?))
    }

    fn generated_iri_value(&self, value: &str) -> Result<String> {
        if Iri::parse(value).is_ok() {
            return Ok(value.to_owned());
        }
        let absolute = format!(
            "{}{value}",
            self.base.as_deref().unwrap_or("http://example.org/")
        );
        Iri::parse(absolute)
            .map(Iri::into_inner)
            .map_err(|error| format!("invalid generated IRI {value:?}: {error}"))
    }

    fn emit_expression(&mut self, node: &str, expression: &Expression, kind: Kind) -> Result<()> {
        match expression {
            Expression::Constant(value, scalar_kind) => {
                let term = if kind.is_iri() {
                    self.generated_iri(value)?
                } else if let Some(datatype) = scalar_kind.datatype() {
                    format!("{}^^<{XSD}{datatype}>", literal(value))
                } else {
                    literal(value)
                };
                self.rml(node, "constant", &term);
            }
            Expression::Reference(value) | Expression::Template(value) => {
                self.references += 1;
                self.rml(
                    node,
                    if matches!(expression, Expression::Reference(_)) {
                        "reference"
                    } else {
                        "template"
                    },
                    &literal(value),
                );
            }
            Expression::Function(function) => self.function(node, function)?,
        }
        Ok(())
    }

    pub(crate) fn field_expression(&mut self, node: &str, value: &Value) -> Result<()> {
        let expression = self.expression(value, Position::Field)?;
        self.emit_expression(node, &expression, Kind::Literal)
    }

    fn function_name(&mut self, node: &str, predicate: &str, value: &Value) -> Result<()> {
        let expression = if let Some(name) = value
            .as_str()
            .filter(|name| !name.contains(':') && !name.contains("$("))
        {
            if name.is_empty() {
                return error("function, parameter, or return name is empty");
            }
            Expression::Constant(format!("{FN}{name}"), ScalarKind::String)
        } else {
            self.expression(value, Position::Datatype)?
        };
        let map = self.node();
        self.emit_expression(&map, &expression, Kind::Iri)?;
        self.rml(node, predicate, &map);
        Ok(())
    }

    fn function(&mut self, node: &str, function: &Map) -> Result<()> {
        let name = required(function, "function")?;
        let (name, output) = if let Value::List(parts) = name {
            let [name, output] = parts.as_slice() else {
                return error("function shorthand requires a function and return name");
            };
            if get(function, "return").is_some() {
                return error("function has two return values");
            }
            (name, Some(output))
        } else {
            (name, get(function, "return"))
        };
        let execution = self.node();
        self.function_name(&execution, "functionMap", name)?;
        if let Some(parameters) = get(function, "parameters") {
            for parameter in parameters.sequence("parameters")? {
                let (name, value) = match parameter {
                    Value::List(pair) => {
                        let [name, value] = pair.as_slice() else {
                            return error("parameter shorthand requires a name and value");
                        };
                        (name.clone(), value.clone())
                    }
                    _ => {
                        let mut map = self.keys(
                            parameter,
                            "parameter",
                            &[
                                "parameter",
                                "value",
                                "function",
                                "parameters",
                                "return",
                                "type",
                                "language",
                                "datatype",
                            ],
                        )?;
                        let name = required(&map, "parameter")?.clone();
                        map.retain(|(key, _)| key != "parameter");
                        (name, Value::Map(map))
                    }
                };
                let input = self.node();
                self.function_name(&input, "parameterMap", &name)?;
                let value = self.term(&value, Position::Object, None)?;
                let map = self.term_map(&value, Position::Object)?;
                self.rml(&input, "inputValueMap", &map);
                self.rml(&execution, "input", &input);
            }
        }
        self.rml(node, "functionExecution", &execution);
        if let Some(output) = output {
            self.function_name(node, "returnMap", output)?;
        }
        Ok(())
    }

    pub(crate) fn add_conditions(&mut self, node: &str, conditions: Option<&Value>) -> Result<()> {
        let Some(conditions) = conditions else {
            return Ok(());
        };
        let conditions = if let Value::List(parts) = conditions {
            if parts
                .iter()
                .all(|part| matches!(part, Value::List(_) | Value::Map(_)))
            {
                parts.as_slice()
            } else {
                std::slice::from_ref(conditions)
            }
        } else {
            std::slice::from_ref(conditions)
        };
        for condition in conditions {
            let function = if let Value::List(parts) = condition {
                let [left, right] = parts.as_slice() else {
                    return error("equality condition needs two expressions");
                };
                vec![
                    ("function".into(), Value::string("equals")),
                    (
                        "parameters".into(),
                        Value::List(vec![
                            Value::List(vec![Value::string("param"), left.clone()]),
                            Value::List(vec![Value::string("compared"), right.clone()]),
                        ]),
                    ),
                ]
            } else {
                let mut function = self.keys(
                    condition,
                    "condition",
                    &["function", "parameters", "return"],
                )?;
                if get(&function, "function").is_none() {
                    let parameters = required(&function, "parameters")?;
                    let mut converted = Vec::new();
                    let mut seen = HashSet::new();
                    for parameter in parameters.sequence("condition parameters")? {
                        let (name, value) = match parameter {
                            Value::List(pair) => {
                                let [name, value] = pair.as_slice() else {
                                    return error("condition parameter needs a name and value");
                                };
                                (name.clone(), value.clone())
                            }
                            _ => {
                                let map = self.keys(
                                    parameter,
                                    "condition parameter",
                                    &["parameter", "value"],
                                )?;
                                (
                                    required(&map, "parameter")?.clone(),
                                    required(&map, "value")?.clone(),
                                )
                            }
                        };
                        let name = match name.text("condition parameter name")? {
                            "str1" => "param",
                            "str2" => "compared",
                            _ => return error("default equality condition requires str1 and str2"),
                        };
                        if !seen.insert(name) {
                            return error("default equality condition repeats a parameter");
                        }
                        converted.push(Value::List(vec![Value::string(name), value]));
                    }
                    if seen.len() != 2 {
                        return error("default equality condition requires str1 and str2");
                    }
                    function = vec![
                        ("function".into(), Value::string("equals")),
                        ("parameters".into(), Value::List(converted)),
                    ];
                }
                function
            };
            let map = self.node();
            self.function(&map, &function)?;
            self.rml(node, "condition", &map);
        }
        Ok(())
    }
}

pub(crate) fn names(value: &Value, label: &str) -> Result<Vec<String>> {
    if value.items().is_empty() {
        return error(format!("{label} cannot be empty"));
    }
    value
        .items()
        .iter()
        .map(|value| Ok(value.text(label)?.to_owned()))
        .collect()
}

fn join_pairs(value: Option<&Value>) -> Result<Vec<(&Value, &Value)>> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let sequence = value.sequence("join condition")?;
    if sequence.is_empty() {
        return error("join condition cannot be empty");
    }
    let pairs = if sequence.iter().all(|part| matches!(part, Value::List(_))) {
        sequence
    } else {
        std::slice::from_ref(value)
    };
    pairs
        .iter()
        .map(|pair| {
            if let [left @ Value::Scalar(..), right @ Value::Scalar(..)] =
                pair.sequence("join condition")?
            {
                Ok((left, right))
            } else {
                error("join condition requires a child expression and a parent expression")
            }
        })
        .collect()
}

fn parse_expression(input: &str, expansion: Option<(usize, &str)>) -> Result<Expression> {
    let (offset, namespace) = expansion.unwrap_or((0, ""));
    let mut parts = Vec::new();
    let mut chars = input[offset..].chars().peekable();
    let mut text = namespace.to_owned();
    while let Some(ch) = chars.next() {
        match (ch, chars.peek()) {
            ('\\', Some(':')) => {
                chars.next();
                text.push(':');
            }
            ('$', Some('(')) => {
                chars.next();
                if !text.is_empty() {
                    parts.push((false, std::mem::take(&mut text)));
                }
                let mut reference = String::new();
                loop {
                    match chars.next() {
                        Some(')') => break,
                        Some('\\')
                            if chars
                                .peek()
                                .is_some_and(|c| matches!(c, '(' | ')' | ':' | '\\')) =>
                        {
                            reference.push(chars.next().expect("peeked escape"));
                        }
                        Some(ch) => reference.push(ch),
                        None => return error("unterminated reference"),
                    }
                }
                parts.push((true, reference));
            }
            _ => text.push(ch),
        }
    }
    if parts.is_empty() {
        return Ok(Expression::Constant(text, ScalarKind::String));
    }
    if parts.len() == 1 && parts[0].0 && text.is_empty() {
        return Ok(Expression::Reference(parts.remove(0).1));
    }
    parts.push((false, text));
    let mut template = String::new();
    for (reference, text) in parts {
        if reference {
            template.push('{');
        }
        for ch in text.chars() {
            if matches!(ch, '{' | '}' | '\\') {
                template.push('\\');
            }
            template.push(ch);
        }
        if reference {
            template.push('}');
        }
    }
    Ok(Expression::Template(template))
}
