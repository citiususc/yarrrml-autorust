use std::{collections::HashSet, rc::Rc};

use oxilangtag::LanguageTag;

use crate::{
    Compiler, FN, Properties, RDF, Result,
    access::suffix,
    blank, error, iri, list, literal, prefix_name,
    yaml::{Value, map, string},
};

const EXPRESSION_KEYS: &str = "value function parameters return";
const GATHER_KEYS: &str = "gather gatherAs strategy empty list bag seq alt";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Subject,
    Predicate,
    Object,
    ClassObject,
    Graph,
    Datatype,
    Language,
    Member,
}

impl Position {
    fn object(self) -> bool {
        matches!(self, Self::Object | Self::ClassObject | Self::Member)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Iri,
    UnsafeIri,
    Uri,
    UnsafeUri,
    Blank,
    Literal,
}

impl Kind {
    fn parse(name: &str) -> Result<Self> {
        match name {
            "iri" => Ok(Self::Iri),
            "unsafeiri" => Ok(Self::UnsafeIri),
            "uri" => Ok(Self::Uri),
            "unsafeuri" => Ok(Self::UnsafeUri),
            "blank" => Ok(Self::Blank),
            "literal" => Ok(Self::Literal),
            _ => error(format!("unknown term type {name:?}")),
        }
    }

    fn resource(self) -> String {
        match self {
            Self::Iri => "rml:IRI",
            Self::UnsafeIri => "rml:UnsafeIRI",
            Self::Uri => "rml:URI",
            Self::UnsafeUri => "rml:UnsafeURI",
            Self::Blank => "rml:BlankNode",
            Self::Literal => "rml:Literal",
        }
        .into()
    }
}

enum Expression {
    Constant(String, Option<&'static str>),
    Reference(String),
    Template(String),
}

impl Compiler {
    fn candidate(&self, text: &str) -> Option<(&str, usize)> {
        let (prefix, rest) = text.split_once(':')?;
        if prefix_name(prefix) && !rest.starts_with([' ', '\t']) && !rest.starts_with("//") {
            self.prefixes
                .get(prefix)
                .map(|namespace| (namespace.as_str(), prefix.len() + 1))
        } else {
            None
        }
    }

    fn parse_expression(&mut self, value: &Value, expand: bool) -> Result<Expression> {
        let text = match value {
            Value::String(text) => text.as_str(),
            Value::Boolean(value) => {
                return Ok(Expression::Constant(value.to_string(), Some("boolean")));
            }
            Value::Number(lexical, datatype) => {
                return Ok(Expression::Constant(lexical.clone(), Some(datatype)));
            }
            _ => return error("expected a scalar expression"),
        };
        let namespace = expand.then(|| self.candidate(text)).flatten();
        let (mut segment, text) = namespace.map_or_else(
            || (String::new(), text),
            |(ns, end)| (ns.to_owned(), &text[end..]),
        );
        let mut pieces = Vec::new();
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\\' && chars.peek() == Some(&':') {
                chars.next();
                segment.push(':');
            } else if ch == '$' && chars.peek() == Some(&'(') {
                chars.next();
                if !segment.is_empty() {
                    pieces.push((false, std::mem::take(&mut segment)));
                }
                let mut reference = String::new();
                loop {
                    match chars.next() {
                        Some(')') => break,
                        Some('(') => return error("unescaped '(' in reference"),
                        Some('\\') => {
                            let escaped = chars.next().ok_or("unfinished escape in reference")?;
                            if !matches!(escaped, '(' | ')' | ':' | '\\') {
                                reference.push('\\');
                            }
                            reference.push(escaped);
                        }
                        Some(ch) => reference.push(ch),
                        None => return error("unterminated reference"),
                    }
                }
                if let Some(fields) = &self.field_scope
                    && !fields.contains(reference.strip_suffix(".#").unwrap_or(&reference))
                {
                    return error(format!("reference to undefined view field {reference:?}"));
                }
                pieces.push((true, reference));
                self.references += 1;
            } else {
                segment.push(ch);
            }
        }
        if pieces.is_empty() {
            return Ok(Expression::Constant(segment, None));
        }
        if !segment.is_empty() {
            pieces.push((false, segment));
        }
        if pieces.len() == 1 && pieces[0].0 {
            return Ok(Expression::Reference(pieces.pop().unwrap().1));
        }
        let mut template = String::new();
        for (reference, piece) in pieces {
            if reference {
                template.push('{');
            }
            template.push_str(&escape_template(&piece));
            if reference {
                template.push('}');
            }
        }
        Ok(Expression::Template(template))
    }

    pub fn static_access(&mut self, text: &str) -> Result<String> {
        match self.parse_expression(&string(text), true)? {
            Expression::Constant(text, _) => Ok(text),
            _ => error("a source or target access requires a static location"),
        }
    }

    pub fn expression_properties(&mut self, value: &Value) -> Result<Properties> {
        if matches!(value, Value::Mapping(_)) {
            let value = self.keys(value, "function parameters return")?;
            self.function(&value, false)
        } else {
            let expression = self.parse_scalar(value)?;
            Ok(vec![self.expression_property(expression, Kind::Literal)?])
        }
    }

    fn parse_scalar(&mut self, value: &Value) -> Result<Expression> {
        self.parse_expression(value, true)
    }

    fn expression_property(
        &self,
        expression: Expression,
        kind: Kind,
    ) -> Result<(&'static str, String)> {
        Ok(match expression {
            Expression::Constant(value, datatype) => {
                let value = match kind {
                    Kind::Literal => {
                        let lexical = literal(&value);
                        match datatype {
                            Some(datatype) => format!("{lexical}^^xsd:{datatype}"),
                            None => lexical,
                        }
                    }
                    Kind::Blank => return error("blank node cannot have a constant value"),
                    _ => self.generated_iri(&value)?,
                };
                ("rml:constant", value)
            }
            Expression::Reference(reference) => ("rml:reference", literal(&reference)),
            Expression::Template(template) => ("rml:template", literal(&template)),
        })
    }

    pub fn normalize_term(&mut self, input: &Value, position: Position) -> Result<Value> {
        match input {
            Value::Mapping(_) => {
                let mut allowed = format!("{EXPRESSION_KEYS} targets");
                if !matches!(position, Position::Datatype | Position::Language) {
                    allowed.push_str(" type");
                }
                if position.object() {
                    allowed.push_str(" datatype language mapping conditions ");
                    allowed.push_str(GATHER_KEYS);
                } else if position == Position::Subject {
                    allowed.push(' ');
                    allowed.push_str(GATHER_KEYS);
                }
                self.keys(input, &allowed)
            }
            Value::Null if matches!(position, Position::Subject | Position::Graph) => {
                Ok(map(&[("type", string("blank"))]))
            }
            Value::String(text) => {
                if position == Position::Graph && text == "defaultGraph" {
                    return Ok(map(&[(
                        "value",
                        string("http://w3id.org/rml/defaultGraph"),
                    )]));
                }
                if matches!(position, Position::Datatype | Position::Language) {
                    return Ok(map(&[("value", input.clone())]));
                }
                let (text, kind) = suffix(text);
                let mut fields = vec![("value", string(text))];
                if let Some(kind) = kind {
                    fields.push(("type", string(kind)));
                }
                Ok(map(&fields))
            }
            Value::Number(_, _) | Value::Boolean(_) if position.object() => {
                Ok(map(&[("value", input.clone())]))
            }
            _ => error("invalid term description"),
        }
    }

    pub fn term(&mut self, value: &Value, position: Position) -> Result<Properties> {
        let value = self.normalize_term(value, position)?;
        self.normalized_term(&value, position)
    }

    pub fn normalized_term(&mut self, value: &Value, position: Position) -> Result<Properties> {
        let collection = gather(value)?;
        let scalar = value.get("value");
        let function = value.get("function");
        let mut datatype = value.get("datatype");
        let language = value.get("language");
        if value.get("mapping").is_some() {
            return error("referencing object cannot be used in this term position");
        }
        if scalar.is_some() && function.is_some() {
            return error("term cannot have both value and function");
        }
        if function.is_none()
            && (value.get("parameters").is_some() || value.get("return").is_some())
        {
            return error("parameters or return requires a function");
        }
        let mut datatype_map = datatype
            .map(|value| self.term(value, Position::Datatype))
            .transpose()?;
        let mut language_map = language
            .map(|value| self.term(value, Position::Language))
            .transpose()?;
        if let (Some(datatype_properties), Some(language_properties)) =
            (&mut datatype_map, &mut language_map)
        {
            let lang_string = format!("<{RDF}langString>");
            if constant_value(datatype_properties) != Some(lang_string.as_str()) {
                return error("a language can only be combined with datatype rdf:langString");
            }
            language_properties.extend(
                datatype_properties
                    .iter()
                    .filter(|(key, _)| *key == "rml:logicalTarget")
                    .cloned(),
            );
            datatype_map = None;
            datatype = None;
        }

        let explicit = value
            .optional_string("type")?
            .map(Kind::parse)
            .transpose()?;
        let is_function =
            function.is_some() || scalar.is_some_and(|v| matches!(v, Value::Mapping(_)));
        let default_kind = match position {
            _ if collection.is_some() && scalar.is_none() && !is_function => Kind::Blank,
            _ if collection.is_some() => Kind::Iri,
            _ if datatype.is_some() || language.is_some() => Kind::Literal,
            Position::Object | Position::Member | Position::Language => Kind::Literal,
            _ => Kind::Iri,
        };
        let kind = explicit.unwrap_or(default_kind);
        if (kind == Kind::Literal && !position.object() && position != Position::Language)
            || (kind == Kind::Blank
                && matches!(
                    position,
                    Position::Predicate | Position::Datatype | Position::Language
                ))
            || ((datatype.is_some() || language.is_some()) && kind != Kind::Literal)
            || (collection.is_some() && kind == Kind::Literal)
        {
            return error("term type is incompatible with its position or modifiers");
        }
        if collection.is_none() && (value.get("strategy").is_some() || value.get("empty").is_some())
        {
            return error("strategy and empty require a collection or container");
        }

        let mut properties = Vec::new();
        let expression = if matches!(scalar, Some(Value::Mapping(_))) {
            properties.extend(self.expression_properties(scalar.unwrap())?);
            None
        } else if function.is_some() {
            properties.extend(self.function(value, false)?);
            None
        } else if let Some(scalar) = scalar {
            if position == Position::Predicate
                && matches!(scalar, Value::String(text) if text == "a")
            {
                Some(Expression::Constant(format!("{RDF}type"), None))
            } else {
                Some(self.parse_scalar(scalar)?)
            }
        } else {
            None
        };

        if expression.is_none() && !is_function && collection.is_none() && kind != Kind::Blank {
            return error("term requires value or function");
        }
        if collection.is_some() && expression.is_none() && !is_function && kind != Kind::Blank {
            return error("IRI collection or container requires a value");
        }
        let is_reference = matches!(expression, Some(Expression::Reference(_)));
        let mut is_template = matches!(expression, Some(Expression::Template(_)));
        if let Some(expression) = expression {
            if let Expression::Constant(text, _) = &expression
                && kind == Kind::Literal
                && (datatype_map.is_some() || language_map.is_some())
            {
                if let Some(datatype) = datatype_map
                    .as_ref()
                    .and_then(|props| simple_constant(props))
                {
                    properties.push(("rml:constant", format!("{}^^{datatype}", literal(text))));
                    datatype_map = None;
                } else if let Some(language) = language_map
                    .as_ref()
                    .and_then(|props| simple_constant(props))
                {
                    let tag = decode_language_literal(language)?;
                    properties.push(("rml:constant", format!("{}@{tag}", literal(text))));
                    language_map = None;
                } else if !text.is_empty() {
                    properties.push(("rml:template", literal(&escape_template(text))));
                    is_template = true;
                } else {
                    properties.push(("rml:functionExecution", constant_function(&literal(text))?));
                }
            } else {
                if position == Position::Language
                    && let Expression::Constant(text, _) = &expression
                {
                    LanguageTag::parse(text.as_str())
                        .map_err(|e| format!("invalid language tag {text:?}: {e}"))?;
                }
                properties.push(self.expression_property(expression, kind)?);
            }
        }
        if let Some((members, collection_kind)) = collection {
            let predicate = match collection_kind {
                "list" => "rdf:List",
                "bag" => "rdf:Bag",
                "seq" => "rdf:Seq",
                "alt" => "rdf:Alt",
                kind => return error(format!("unknown collection or container type {kind:?}")),
            };
            let mut maps = Vec::new();
            for member in members.items() {
                let member = self.object_modifier(member, None)?;
                if member.get("mapping").is_some() {
                    maps.extend(self.ref_objects(&member)?);
                } else {
                    maps.push(blank(&self.normalized_term(&member, Position::Member)?));
                }
            }
            if maps.is_empty() {
                return error("gather must have at least one member");
            }
            properties.extend([
                ("rml:gather", list(&maps)),
                ("rml:gatherAs", predicate.into()),
            ]);
            if let Some(strategy) = value.optional_string("strategy")? {
                if !matches!(strategy, "append" | "cartesianProduct") {
                    return error(format!("unknown gather strategy {strategy:?}"));
                }
                properties.push(("rml:strategy", format!("rml:{strategy}")));
            }
            if let Some(empty) = value.get("empty") {
                let Value::Boolean(empty) = empty else {
                    return error("empty must be boolean");
                };
                properties.push(("rml:allowEmptyListAndContainer", empty.to_string()));
            }
        }

        let needs_kind = match kind {
            Kind::Blank => collection.is_none() || explicit.is_some(),
            Kind::Literal => is_template && datatype.is_none() && language.is_none(),
            Kind::Iri => position.object() && (is_reference || is_function),
            _ => true,
        };
        if needs_kind {
            properties.push(("rml:termType", kind.resource()));
        }
        if let Some(datatype) = datatype_map {
            properties.push(("rml:datatypeMap", blank(&datatype)));
        }
        if let Some(language) = language_map {
            properties.push(("rml:languageMap", blank(&language)));
        }
        if let Some(conditions) = value.get("conditions") {
            properties.extend(self.conditions(conditions)?);
        }
        self.term_targets(value, &mut properties)?;
        Ok(properties)
    }

    pub fn object_modifier(&mut self, input: &Value, shared: Option<&Value>) -> Result<Value> {
        let (input, modifier) = if let Value::Sequence(items) = input {
            if items.len() != 2 {
                return error("object shortcut requires value and datatype or language");
            }
            (&items[0], Some(&items[1]))
        } else {
            (input, shared)
        };
        let mut term = self.normalize_term(input, Position::Object)?;
        if let Some(modifier) = modifier {
            let text = modifier.string()?;
            let (key, text) = if let Some(language) = text.strip_suffix("~lang") {
                ("language", language)
            } else {
                ("datatype", text)
            };
            if term.get("datatype").is_none()
                && term.get("language").is_none()
                && let Value::Mapping(entries) = &mut term
            {
                entries.push((key.into(), string(text)));
            }
        }
        Ok(term)
    }

    fn function_name(&self, value: &Value) -> Result<String> {
        let name = value.string()?.trim();
        if name.is_empty()
            || name
                .chars()
                .any(|ch| ch.is_whitespace() || "()<>\",=\\".contains(ch))
        {
            return error(format!(
                "invalid function, parameter or output name {name:?}"
            ));
        }
        let expanded = if let Some((namespace, end)) = self.candidate(name) {
            format!("{namespace}{}", &name[end..])
        } else if name.contains(':') {
            name.to_owned()
        } else {
            if !name.bytes().enumerate().all(|(i, b)| {
                b.is_ascii_alphanumeric() || b == b'_' || (i > 0 && b".-".contains(&b))
            }) {
                return error(format!(
                    "invalid function, parameter or output name {name:?}"
                ));
            }
            format!("{FN}{name}")
        };
        self.generated_iri(&expanded)
    }

    fn function(&mut self, value: &Value, condition: bool) -> Result<Properties> {
        let function = value.get("function");
        let implicit_equal = condition && function.is_none();
        let (function, short_return) = match function {
            Some(Value::Sequence(items)) => {
                if items.len() != 2 {
                    return error("function shortcut requires function and output name");
                }
                (self.function_name(&items[0])?, Some(&items[1]))
            }
            Some(name) => (self.function_name(name)?, None),
            None if implicit_equal => (iri(&format!("{FN}equals"))?, None),
            None => return error("missing function"),
        };
        let named_return = value.get("return");
        if short_return.is_some() && named_return.is_some() {
            return error("function specifies two return names");
        }
        let mut execution = vec![("rml:functionMap", blank(&vec![("rml:constant", function)]))];
        if let Some(parameters) = value.get("parameters") {
            let mut equality_parameters = [false; 2];
            for parameter in parameters.sequence()? {
                let normalized;
                let (name, value) = match parameter {
                    Value::Sequence(values) if values.len() == 2 => (&values[0], &values[1]),
                    Value::Sequence(_) => {
                        return error("parameter shortcut requires name and value");
                    }
                    _ => {
                        normalized = self.keys(parameter, "parameter value")?;
                        (
                            normalized.required("parameter")?,
                            normalized.required("value")?,
                        )
                    }
                };
                let name = if implicit_equal {
                    match name.string()? {
                        "str1" if !std::mem::replace(&mut equality_parameters[0], true) => {
                            self.function_name(&string("param"))?
                        }
                        "str2" if !std::mem::replace(&mut equality_parameters[1], true) => {
                            self.function_name(&string("compared"))?
                        }
                        other => {
                            return error(format!("unknown implicit equality parameter {other:?}"));
                        }
                    }
                } else {
                    self.function_name(name)?
                };
                let value_map = self.term(value, Position::Member)?;
                execution.push((
                    "rml:input",
                    blank(&vec![
                        ("rml:parameterMap", blank(&vec![("rml:constant", name)])),
                        ("rml:inputValueMap", blank(&value_map)),
                    ]),
                ));
            }
            if implicit_equal && equality_parameters != [true, true] {
                return error("implicit equality requires both str1 and str2 parameters");
            }
        } else if implicit_equal {
            return error("condition requires a function or equality parameters");
        }
        let mut properties = vec![("rml:functionExecution", blank(&execution))];
        if let Some(output) = named_return.or(short_return) {
            properties.push((
                "rml:returnMap",
                blank(&vec![("rml:constant", self.function_name(output)?)]),
            ));
        }
        Ok(properties)
    }

    pub fn conditions(&mut self, input: &Value) -> Result<Properties> {
        let conditions = if expression_pair(input).is_some() {
            std::slice::from_ref(input)
        } else {
            input.items()
        };
        if conditions.is_empty() {
            return error("conditions sequence is empty");
        }
        let mut properties = Vec::new();
        for condition in conditions {
            let description = if let Some((first, second)) = expression_pair(condition) {
                map(&[(
                    "parameters",
                    Value::Sequence(vec![
                        Value::Sequence(vec![string("str1"), first.clone()]),
                        Value::Sequence(vec![string("str2"), second.clone()]),
                    ]),
                )])
            } else {
                self.keys(condition, "function parameters return")
                    .map_err(|_| "condition must be a function or expression pair".to_owned())?
            };
            properties.push(("rml:condition", blank(&self.function(&description, true)?)));
        }
        Ok(properties)
    }

    pub fn joins(
        &mut self,
        input: Option<&Value>,
        reverse: bool,
        parent_scope: Option<Rc<HashSet<String>>>,
    ) -> Result<Properties> {
        let Some(input) = input else {
            return Ok(Vec::new());
        };
        let pairs = if expression_pair(input).is_some() {
            std::slice::from_ref(input)
        } else {
            input.sequence()?
        };
        if pairs.is_empty() {
            return error("join condition sequence is empty");
        }
        pairs
            .iter()
            .map(|pair| {
                let (child, parent) = expression_pair(pair)
                    .ok_or("join condition must be a [child expression, parent expression] pair")?;
                let (child, parent) = if reverse {
                    (parent, child)
                } else {
                    (child, parent)
                };
                let child = self.expression_properties(child)?;
                let child_scope = std::mem::replace(&mut self.field_scope, parent_scope.clone());
                let parent = self.expression_properties(parent);
                self.field_scope = child_scope;
                Ok((
                    "rml:joinCondition",
                    blank(&vec![
                        ("rml:childMap", blank(&child)),
                        ("rml:parentMap", blank(&parent?)),
                    ]),
                ))
            })
            .collect()
    }
}

pub fn expression_pair(value: &Value) -> Option<(&Value, &Value)> {
    let values = value.sequence().ok()?;
    match values {
        [first @ Value::String(_), second @ Value::String(_)] => Some((first, second)),
        _ => None,
    }
}

pub fn gather(value: &Value) -> Result<Option<(&Value, &str)>> {
    let mut collection = value
        .get("gather")
        .map(|members| Ok::<_, String>((members, value.required("gatherAs")?.string()?)))
        .transpose()?;
    for kind in ["list", "bag", "seq", "alt"] {
        if let Some(members) = value.get(kind) {
            if collection.is_some() || value.get("gatherAs").is_some() {
                return error("term specifies multiple collection forms");
            }
            collection = Some((members, kind));
        }
    }
    if collection.is_none() && value.get("gatherAs").is_some() {
        return error("gatherAs requires gather");
    }
    Ok(collection)
}

pub fn rdf_type() -> String {
    format!("<{RDF}type>")
}

fn escape_template(text: &str) -> String {
    let mut result = String::new();
    for ch in text.chars() {
        if matches!(ch, '{' | '}' | '\\') {
            result.push('\\');
        }
        result.push(ch);
    }
    result
}

fn constant_value(properties: &Properties) -> Option<&str> {
    properties
        .iter()
        .find(|(key, _)| *key == "rml:constant")
        .map(|(_, value)| value.as_str())
}

fn simple_constant(properties: &Properties) -> Option<&str> {
    (properties.len() == 1)
        .then(|| constant_value(properties))
        .flatten()
}

fn decode_language_literal(value: &str) -> Result<&str> {
    // A validated language tag consists entirely of ASCII letters, digits and hyphens.
    let tag = value.trim_matches('"');
    LanguageTag::parse(tag).map_err(|e| format!("invalid language tag {tag:?}: {e}"))?;
    Ok(tag)
}

fn constant_function(value: &str) -> Result<String> {
    let mut execution = vec![(
        "rml:functionMap",
        blank(&vec![("rml:constant", iri(&format!("{FN}IF"))?)]),
    )];
    for (name, value) in [
        ("boolParam", "true"),
        ("thenValue", value),
        ("elseValue", value),
    ] {
        execution.push((
            "rml:input",
            blank(&vec![
                (
                    "rml:parameterMap",
                    blank(&vec![("rml:constant", iri(&format!("{FN}{name}"))?)]),
                ),
                (
                    "rml:inputValueMap",
                    blank(&vec![("rml:constant", value.into())]),
                ),
            ]),
        ));
    }
    Ok(blank(&execution))
}
