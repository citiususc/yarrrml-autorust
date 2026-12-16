use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Position {
    Subject,
    Predicate,
    Object,
    Class,
    Graph,
    Datatype,
    Language,
    Input,
}
impl Position {
    fn object(self) -> bool {
        matches!(self, Self::Object | Self::Class | Self::Input)
    }
    fn default(self) -> &'static str {
        match self {
            Self::Object | Self::Language | Self::Input => "literal",
            _ => "iri",
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Expression {
    Constant(String),
    Reference(String),
    Template(String),
}

fn escape_template(s: &str) -> String {
    let mut result = String::new();
    for c in s.chars() {
        if "{}\\".contains(c) {
            result.push('\\');
        }
        result.push(c);
    }
    result
}

fn suffix(s: &str) -> (&str, Option<&str>) {
    if let Some((head, tail)) = s.rsplit_once('~') {
        if !tail.is_empty()
            && tail
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return (head, Some(tail));
        }
    }
    (s, None)
}

impl Compiler {
    pub fn expression(&self, source: &str) -> Result<Expression> {
        let mut parts = Vec::new();
        let mut rest = source;
        let mut first = true;
        while let Some((constant, from_ref)) = rest.split_once("$(") {
            if !constant.is_empty() {
                let value = if first {
                    self.expand(constant)
                } else {
                    constant.into()
                };
                parts.push((false, value.replace("\\:", ":")));
            }
            let mut reference = String::new();
            let mut iter = from_ref.char_indices();
            let end = loop {
                match iter.next() {
                    Some((i, ')')) => break i,
                    Some((_, '\\')) => match iter.next() {
                        Some((_, c @ ('(' | ')' | ':' | '\\'))) => reference.push(c),
                        _ => return Err(format!("invalid reference escape in {source:?}")),
                    },
                    Some((_, '(')) => return Err(format!("unescaped '(' in reference {source:?}")),
                    Some((_, c)) => reference.push(c),
                    None => return Err(format!("unterminated reference in {source:?}")),
                }
            };
            parts.push((true, reference));
            rest = &from_ref[end + 1..];
            first = false;
        }
        if first {
            return Ok(Expression::Constant(self.expand(rest).replace("\\:", ":")));
        }
        if !rest.is_empty() {
            parts.push((false, rest.replace("\\:", ":")));
        }
        if parts.len() == 1 {
            return Ok(Expression::Reference(parts.remove(0).1));
        }
        let mut template = String::new();
        for (reference, value) in parts {
            if reference {
                template.push('{');
            }
            template.push_str(&escape_template(&value));
            if reference {
                template.push('}');
            }
        }
        Ok(Expression::Template(template))
    }

    pub fn expression_triple<T: Into<Term>>(
        &mut self,
        node: &NamedOrBlankNode,
        expression: &Expression,
        constant: impl FnOnce(&str) -> T,
    ) {
        match expression {
            Expression::Constant(s) => self.add(node, "constant", constant(s)),
            Expression::Reference(s) => {
                self.references += 1;
                self.add(node, "reference", literal(s));
            }
            Expression::Template(s) => {
                self.references += 1;
                self.add(node, "template", literal(s));
            }
        }
    }

    pub fn term_value<'v>(&self, v: &'v Value) -> &'v Value {
        if !get(v, "function").null() {
            return v;
        }
        if matches!(v, Value::Map(_)) {
            return get(v, "value");
        }
        v
    }

    pub fn is_constant(&self, v: &Value) -> Result<bool> {
        let Some(value) = self.term_value(v).text() else {
            return Ok(false);
        };
        let value = if matches!(v, Value::Scalar(..)) {
            suffix(value).0
        } else {
            value
        };
        Ok(matches!(self.expression(value)?, Expression::Constant(_)))
    }

    pub fn term_type(&self, v: &Value, position: Position) -> Result<&'static str> {
        let value = self.term_value(v);
        let gather = gather(v).is_some();
        let default = if gather {
            if value.null() {
                "blank"
            } else {
                "iri"
            }
        } else if v.null() && matches!(position, Position::Subject | Position::Graph) {
            "blank"
        } else if position.object() && value.typed().is_some() {
            "literal"
        } else {
            position.default()
        };
        let explicit = term_suffix(v, position);
        if v.get("type").is_some() && explicit.is_none() {
            return Err("term type requires a string value".into());
        }
        let ty = match explicit.unwrap_or(default) {
            "iri" => "iri",
            "unsafeiri" => "unsafeiri",
            "uri" => "uri",
            "unsafeuri" => "unsafeuri",
            "literal" if position.object() || position == Position::Language => "literal",
            "blank"
                if position.object() || matches!(position, Position::Graph | Position::Subject) =>
            {
                "blank"
            }
            ty => return Err(format!("invalid type {ty:?} in {position:?} term")),
        };
        if gather && ty == "literal" {
            return Err("a collection cannot have literal term type".into());
        }
        Ok(ty)
    }

    pub fn term(
        &mut self,
        v: &Value,
        position: Position,
        base: Option<&str>,
        conditions: &Value,
    ) -> Result<NamedOrBlankNode> {
        let node = self.new_blank();
        let mut allowed = vec![
            "value",
            "type",
            "function",
            "parameters",
            "return",
            "targets",
        ];
        if position.object() {
            allowed.extend(["conditions", "datatype", "language", "mapping"]);
        }
        if position.object() || position == Position::Subject {
            allowed.extend([
                "gather", "gatherAs", "strategy", "empty", "list", "bag", "seq", "alt",
            ]);
        }
        self.validate_keys(v, &allowed, "term");
        let value = self.term_value(v);
        let ty = self.term_type(v, position)?;
        let gathering = gather(v);
        let shortcuts = ["list", "bag", "seq", "alt"]
            .into_iter()
            .filter(|k| v.get(k).is_some())
            .count();
        let long_gather = v.get("gather").is_some() || v.get("gatherAs").is_some();
        if shortcuts + usize::from(long_gather) > 1 {
            return Err("a term can only declare one collection or container".into());
        }
        if long_gather && (v.at("gather").null() || v.at("gatherAs").null()) {
            return Err("a collection requires both gather and gatherAs".into());
        }
        let has_function = !get(value, "function").null();
        if has_function && !get(value, "value").null() {
            return Err("a term cannot have both a value and a function".into());
        }
        let language = v.at("language");
        let data_type = v.at("datatype");
        let mut expression = None;
        let mut inherent = if position.object() {
            "literal"
        } else {
            position.default()
        };
        if let Some(text) = value.text() {
            let text = if matches!(v, Value::Scalar(..))
                && !matches!(position, Position::Language | Position::Datatype)
            {
                suffix(text).0
            } else {
                text
            };
            let parsed = if position == Position::Predicate && text == "a" {
                Expression::Constant(format!("{RDF}type"))
            } else if position == Position::Graph && text == "defaultGraph" {
                Expression::Constant(format!("{RML}defaultGraph"))
            } else {
                self.expression(text)?
            };
            if ty == "blank" && matches!(parsed, Expression::Constant(_)) {
                return Err("blank node cannot have a constant value".into());
            }
            inherent = match &parsed {
                Expression::Constant(_) => ty,
                Expression::Reference(_) if position.object() => "literal",
                Expression::Template(_)
                    if position.object() && language.null() && data_type.null() =>
                {
                    "iri"
                }
                _ => inherent,
            };
            if gathering.is_some() && !value.null() {
                inherent = if position.object() { "blank" } else { "iri" };
            }
            let data_type_constant = data_type.text().map(|s| self.expression(s)).transpose()?;
            if !data_type.null()
                && !language.null()
                && data_type_constant != Some(Expression::Constant(format!("{RDF}langString")))
            {
                return Err("an object cannot have both datatype and language unless the datatype is rdf:langString".into());
            }
            let explicit_constant_dt = match (&parsed, data_type_constant) {
                (Expression::Constant(_), Some(Expression::Constant(dt))) if language.null() => {
                    Some(iri(&dt))
                }
                _ => None,
            };
            let natural = value.typed().map(datatype);
            let literal_dt = explicit_constant_dt.as_ref().or(natural.as_ref());
            let constant = |s: &str| -> Term {
                let content = scalar_lexical(value, s);
                if ty == "literal" {
                    if let Some(dt) = literal_dt {
                        Literal::new_typed_literal(content, dt.clone()).into()
                    } else {
                        literal(&content).into()
                    }
                } else if scheme(&content) {
                    iri(&content).into()
                } else {
                    iri(&format!(
                        "{}{content}",
                        base.unwrap_or("http://example.org/")
                    ))
                    .into()
                }
            };
            self.expression_triple(&node, &parsed, constant);
            if explicit_constant_dt.is_some() {
                expression = Some(true);
            }
        } else if has_function {
            self.function(&node, value, false)?;
        } else if !value.null() {
            return Err("term value must be an expression or a function".into());
        } else if ty != "blank" && gathering.is_none() {
            return Err(format!("{position:?} term requires a value"));
        }

        if let Some((kind, members)) = gathering {
            if !matches!(
                position,
                Position::Subject | Position::Object | Position::Class | Position::Input
            ) {
                return Err("collection is not allowed in this term position".into());
            }
            let class = match kind {
                "list" => "List",
                "bag" => "Bag",
                "seq" => "Seq",
                "alt" => "Alt",
                _ => return Err(format!("invalid collection kind {kind:?}")),
            };
            let mut list = Vec::new();
            for member in members.optional_items() {
                let member = decorated(member, &NULL)?;
                if !member.at("mapping").null() {
                    list.extend(self.ref_objects(&member, None, false)?);
                } else {
                    list.push(self.term(&member, Position::Object, base, &NULL)?);
                }
            }
            let list = self.list(list);
            self.add(&node, "gather", list);
            self.add(&node, "gatherAs", rdf(class));
            if let Some(strategy) = v.at("strategy").text() {
                if !["append", "cartesianProduct"].contains(&strategy) {
                    return Err(format!("invalid collection strategy {strategy:?}"));
                }
                self.add(&node, "strategy", rml(strategy));
            }
            if let Some(empty) = v.at("empty").text() {
                if v.at("empty").typed() != Some("boolean") {
                    return Err("empty must be a boolean".into());
                }
                self.add(
                    &node,
                    "allowEmptyListAndContainer",
                    Literal::new_typed_literal(empty.to_ascii_lowercase(), datatype("boolean")),
                );
            }
        }

        let explicit = term_suffix(v, position).is_some();
        if (ty != inherent
            || ty == "blank"
            || ty == "literal" && explicit && position == Position::Class)
            && !(gathering.is_some() && value.null() && ty == "blank")
        {
            let term_type = match ty {
                "iri" => "IRI",
                "uri" => "URI",
                "unsafeiri" => "UnsafeIRI",
                "unsafeuri" => "UnsafeURI",
                "blank" => "BlankNode",
                _ => "Literal",
            };
            self.add(&node, "termType", rml(term_type));
        }
        if !data_type.null() || !language.null() {
            if !position.object() || ty != "literal" {
                return Err("datatype and language require a literal object".into());
            }
            if !language.null() {
                let lang = self.term(language, Position::Language, base, &NULL)?;
                self.add(&node, "languageMap", lang);
            } else if expression != Some(true) {
                let dt = self.term(data_type, Position::Datatype, base, &NULL)?;
                self.add(&node, "datatypeMap", dt);
            }
        }
        for target in self.term_targets(get(v, "targets"))? {
            self.add(&node, "logicalTarget", target);
        }
        self.conditions(&node, conditions)?;
        self.conditions(&node, get(v, "conditions"))?;
        Ok(node)
    }

    pub fn function(
        &mut self,
        node: &NamedOrBlankNode,
        value: &Value,
        condition: bool,
    ) -> Result<()> {
        let function = get(value, "function");
        let (name, return_name) = match function {
            Value::List(pair) if pair.len() == 2 => (pair[0].required("function")?, &pair[1]),
            Value::Null if condition => ("equals", &NULL),
            _ => (function.required("function")?, value.at("return")),
        };
        let execution = self.new_blank();
        let function_map = self.new_blank();
        let equals = condition && matches!(name, "equal" | "equals");
        let function_iri = self.function_iri(if equals { "equals" } else { name })?;
        self.add(&function_map, "constant", function_iri);
        self.add(&execution, "functionMap", function_map);
        for parameter in get(value, "parameters").optional_items() {
            self.validate_keys(parameter, &["parameter", "value"], "function parameter");
            let (parameter_name, value) = match parameter {
                Value::List(pair) if pair.len() == 2 => (pair[0].required("parameter")?, &pair[1]),
                _ => (
                    get(parameter, "parameter").required("parameter")?,
                    get(parameter, "value"),
                ),
            };
            let input = self.new_blank();
            let parameter = self.new_blank();
            let name = match (equals, parameter_name) {
                (true, "str1") => "param",
                (true, "str2") => "compared",
                _ => parameter_name,
            };
            self.add(&parameter, "constant", self.function_iri(name)?);
            let mapped = self.term(value, Position::Input, None, &NULL)?;
            self.add(&input, "parameterMap", parameter);
            self.add(&input, "inputValueMap", mapped);
            self.add(&execution, "input", input);
        }
        self.add(node, "functionExecution", execution);
        if !return_name.null() {
            let returned = self.new_blank();
            self.add(
                &returned,
                "constant",
                self.function_iri(return_name.required("return")?)?,
            );
            self.add(node, "returnMap", returned);
        }
        Ok(())
    }

    pub fn conditions(&mut self, node: &NamedOrBlankNode, values: &Value) -> Result<()> {
        for condition in condition_items(values) {
            let value = match condition {
                Value::List(pair) if pair.len() == 2 => Value::Map(vec![(
                    "parameters".into(),
                    Value::List(vec![
                        Value::List(vec![Value::string("param"), pair[0].clone()]),
                        Value::List(vec![Value::string("compared"), pair[1].clone()]),
                    ]),
                )]),
                Value::Map(_) => condition.clone(),
                _ => return Err("condition must be a function or an expression pair".into()),
            };
            let guard = self.new_blank();
            self.function(&guard, &value, true)?;
            self.add(node, "condition", guard);
        }
        Ok(())
    }

    pub fn join_conditions(
        &mut self,
        node: &NamedOrBlankNode,
        values: &Value,
        swap: bool,
    ) -> Result<()> {
        for condition in condition_items(values) {
            let Value::List(pair) = condition else {
                return Err("join condition must be a child/parent expression pair".into());
            };
            if pair.len() != 2 {
                return Err("join condition must have exactly two expressions".into());
            }
            let join = self.new_blank();
            for (i, key) in ["childMap", "parentMap"].into_iter().enumerate() {
                let expression = self
                    .expression(pair[if swap { 1 - i } else { i }].required("join expression")?)?;
                let map = self.new_blank();
                self.expression_triple(&map, &expression, literal);
                self.add(&join, key, map);
            }
            self.add(node, "joinCondition", join);
        }
        Ok(())
    }
}

fn condition_items(v: &Value) -> &[Value] {
    if let Value::List(list) = v {
        if list.iter().all(|v| matches!(v, Value::Scalar(..))) && !list.is_empty() {
            return std::slice::from_ref(v);
        }
    }
    v.optional_items()
}

pub fn gather(v: &Value) -> Option<(&str, &Value)> {
    for k in ["list", "bag", "seq", "alt"] {
        if let Some(members) = v.get(k) {
            return Some((k, members));
        }
    }
    v.get("gather")
        .or_else(|| v.get("gatherAs"))
        .map(|_| (v.at("gatherAs").text().unwrap_or(""), v.at("gather")))
}

pub fn decorated(v: &Value, fallback: &Value) -> Result<Value> {
    let (value, annotation) = match v {
        Value::List(pair) if pair.len() == 2 => (&pair[0], &pair[1]),
        Value::List(_) => {
            return Err("object shortcut requires a value and datatype or language".into())
        }
        _ => (v, fallback),
    };
    if annotation.null() {
        return Ok(value.clone());
    }
    let annotation = annotation.required("datatype or language")?;
    let (key, term) = if let Some(language) = annotation.strip_suffix("~lang") {
        ("language", language)
    } else {
        ("datatype", annotation)
    };
    let mut map = as_term_map(value);
    if value.get("datatype").is_none() && value.get("language").is_none() {
        map.push((key.into(), Value::string(term)));
    }
    Ok(Value::Map(map))
}

pub fn as_term_map(value: &Value) -> Vec<(String, Value)> {
    match value {
        Value::Map(entries) => entries.clone(),
        Value::Scalar(text, _) if suffix(text).1.is_some() => {
            let (expression, ty) = suffix(text);
            vec![
                ("value".into(), Value::string(expression)),
                ("type".into(), Value::string(ty.unwrap())),
            ]
        }
        _ => vec![("value".into(), value.clone())],
    }
}

fn term_suffix(value: &Value, position: Position) -> Option<&str> {
    match (value, position) {
        (_, Position::Language | Position::Datatype) => None,
        (Value::Scalar(text, _), _) => suffix(text).1,
        _ => value.at("type").text(),
    }
}

fn scalar_lexical(value: &Value, text: &str) -> String {
    match value.typed() {
        Some("boolean") => text.to_ascii_lowercase(),
        Some("double") => match text.to_ascii_lowercase().as_str() {
            ".inf" | "+.inf" => "INF".into(),
            "-.inf" => "-INF".into(),
            ".nan" => "NaN".into(),
            _ => text.into(),
        },
        Some("integer") if text.starts_with("0x") || text.starts_with("0o") => {
            let radix = if text.starts_with("0x") { 16 } else { 8 };
            let mut decimal = vec![0u32];
            for c in text[2..].chars() {
                let mut carry = c.to_digit(radix).unwrap();
                for digit in &mut decimal {
                    let next = *digit * radix + carry;
                    *digit = next % 10;
                    carry = next / 10;
                }
                while carry != 0 {
                    decimal.push(carry % 10);
                    carry /= 10;
                }
            }
            decimal
                .into_iter()
                .rev()
                .map(|n| char::from_digit(n, 10).unwrap())
                .collect()
        }
        _ => text.into(),
    }
}
