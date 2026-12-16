use crate::term::names;
use crate::*;
use yaml::required;

const CSVW: &str = "http://www.w3.org/ns/csvw#";
const D2RQ: &str = "http://www.wiwiss.fu-berlin.de/suhl/bizer/D2RQ/0.1#";
const SD: &str = "http://www.w3.org/ns/sparql-service-description#";
const TD: &str = "https://www.w3.org/2019/wot/td#";
const HCTL: &str = "https://www.w3.org/2019/wot/hypermedia#";
const SECURITY: &str = "https://www.w3.org/2019/wot/security#";
const DCAT: &str = "http://www.w3.org/ns/dcat#";

#[derive(Clone)]
pub(crate) enum Source {
    Named(String),
    Inline {
        properties: Map,
        access: String,
        formulation: &'static str,
        wot: Option<String>,
    },
}

impl Translator {
    pub(crate) fn index_things(&mut self, root: &Map) {
        fn count(source: &Value) -> usize {
            let Value::Map(map) = source else {
                return 0;
            };
            if get(map, "type").and_then(Value::as_str) != Some("wot") {
                return 0;
            }
            get(map, "access").map_or(0, |access| access.items().len())
        }
        let mut next = 0;
        for (key, value) in root {
            let Value::Map(entries) = value else {
                continue;
            };
            match key.as_str() {
                "sources" => {
                    for (name, value) in entries {
                        let description = match value {
                            Value::Map(map) => get(map, "viewOn").unwrap_or(value),
                            _ => value,
                        };
                        let count = count(description);
                        self.thing_indices
                            .insert((true, name.clone()), next..next + count);
                        next += count;
                    }
                }
                "mappings" => {
                    for (name, value) in entries {
                        let Value::Map(mapping) = value else {
                            continue;
                        };
                        let count = mapping
                            .iter()
                            .rev()
                            .find(|(key, _)| alias(key) == "sources")
                            .map_or(0, |(_, value)| value.items().iter().map(count).sum());
                        self.thing_indices
                            .insert((false, name.clone()), next..next + count);
                        next += count;
                    }
                }
                _ => {}
            }
        }
    }

    pub(crate) fn resolve_sources(&mut self, value: &Value) -> Result<Vec<Source>> {
        let specifications =
            descriptions(value, |name| get(&self.source_definitions, name).is_some());
        let mut sources = Vec::new();
        for specification in specifications {
            let name = match specification {
                Value::List(items) if items.len() == 1 => items[0].as_str(),
                other => other.as_str(),
            };
            if let Some(name) = name
                .filter(|name| get(&self.source_definitions, name).is_some() || !name.contains('~'))
            {
                sources.extend(self.named_source(name)?.into_iter().map(Source::Named));
            } else {
                sources.extend(self.source_specs(specification, false)?);
            }
        }
        Ok(sources)
    }

    pub(crate) fn named_source(&mut self, name: &str) -> Result<Vec<String>> {
        if let Some(ids) = self.sources.get(name) {
            return Ok(ids.clone());
        }
        let value = get(&self.source_definitions, name)
            .cloned()
            .ok_or_else(|| format!("undefined source {name:?}"))?;
        if !self.active_sources.insert(name.to_owned()) {
            return error(format!("cyclic view source or join involving {name:?}"));
        }
        let previous_owner = self.source_owner.replace((true, name.to_owned()));
        let ids = if is_view(&value) {
            let id = self.rule(name)?;
            self.view(&value, &id)?;
            vec![id]
        } else {
            let sources = self.source_specs(&value, true)?;
            let sequence = matches!(&value, Value::Map(map) if matches!(get(map, "access"), Some(Value::List(_))));
            let mut ids = Vec::new();
            for (index, source) in sources.iter().enumerate() {
                let name = if sequence {
                    format!("{name}_{index}")
                } else {
                    name.into()
                };
                let id = self.rule(&name)?;
                self.emit_source(source, &id)?;
                ids.push(id);
            }
            ids
        };
        self.source_owner = previous_owner;
        self.active_sources.remove(name);
        self.sources.insert(name.to_owned(), ids.clone());
        Ok(ids)
    }

    fn source_specs(&mut self, value: &Value, named: bool) -> Result<Vec<Source>> {
        let properties = match value {
            Value::Map(_) => self.keys(
                value,
                "source",
                &[
                    "access",
                    "type",
                    "referenceFormulation",
                    "iterator",
                    "namespaces",
                    "delimiter",
                    "root",
                    "encoding",
                    "compression",
                    "nullValues",
                    "credentials",
                    "contentType",
                    "operationType",
                    "security",
                ],
            )?,
            _ => {
                let parts = value.items();
                let [path, rest @ ..] = parts else {
                    return error("source shortcut requires access");
                };
                if rest.len() > 1 {
                    return error("source shortcut has more than two elements");
                }
                let path = path.text("source access")?;
                let mut properties = Vec::new();
                if let Some((access, formulation)) = path.rsplit_once('~') {
                    properties.push(("access".into(), Value::string(access)));
                    properties.push(("referenceFormulation".into(), Value::string(formulation)));
                } else if named {
                    properties.push(("access".into(), Value::string(path)));
                } else {
                    return error(format!("undefined source {path:?}"));
                }
                if let Some(iterator) = rest.first() {
                    properties.push(("iterator".into(), iterator.clone()));
                }
                properties
            }
        };
        let accesses = names(required(&properties, "access")?, "source access")?;
        let mut sources = Vec::new();
        let mut previous = None;
        for access in accesses {
            if access.is_empty() {
                return error("source access is empty");
            }
            if access.starts_with("jdbc:") && get(&properties, "type").is_none() {
                return error("database source requires a type");
            }
            let kind = source_kind(&properties, &access)?;
            let formulation = if let Some(formulation) =
                property(&properties, "referenceFormulation")?
            {
                reference_formulation(formulation)?
            } else {
                match kind {
                    "localfile" | "remotefile" => match access.rsplit_once('.').map(|(_, ext)| ext)
                    {
                        Some("csv") => "CSV",
                        Some("json") => "JSONPath",
                        Some("xml") => "XPath",
                        _ => {
                            return error(format!(
                                "cannot infer reference formulation for {access:?}"
                            ));
                        }
                    },
                    "wot" | "sparql" => return error("missing referenceFormulation"),
                    _ => "SQL2008Query",
                }
            };
            if previous.is_some_and(|previous| previous != formulation) {
                return error("access entries have different reference formulations");
            }
            previous = Some(formulation);
            if formulation != "CSV" {
                required(&properties, "iterator")?.text("iterator")?;
            }
            let wot = if kind == "wot" {
                Some(self.thing(&properties, &access)?)
            } else {
                None
            };
            sources.push(Source::Inline {
                properties: properties.clone(),
                access,
                formulation,
                wot,
            });
        }
        Ok(sources)
    }

    pub(crate) fn source_node(&mut self, source: &Source) -> Result<String> {
        match source {
            Source::Named(name) => Ok(name.clone()),
            Source::Inline { .. } => {
                let node = self.node();
                self.emit_source(source, &node)?;
                Ok(node)
            }
        }
    }

    fn emit_source(&mut self, source: &Source, logical: &str) -> Result<()> {
        let Source::Inline {
            properties,
            access,
            formulation,
            wot,
            ..
        } = source
        else {
            return error("expected an inline source description");
        };
        let kind = source_kind(properties, access)?;
        let mut node = wot.clone().unwrap_or_else(|| self.node());
        let delimiter = property(properties, "delimiter")?.unwrap_or(",");
        if delimiter != "," && *formulation != "CSV" {
            return error("delimiter requires the CSV reference formulation");
        }
        match kind {
            "localfile" | "remotefile" if delimiter != "," => {
                self.class(&node, &format!("{CSVW}Table"));
                self.triple(&node, &format!("{CSVW}url"), &literal(access));
                let dialect = self.node();
                self.class(&dialect, &format!("{CSVW}Dialect"));
                self.triple(&dialect, &format!("{CSVW}delimiter"), &literal(delimiter));
                self.triple(&node, &format!("{CSVW}dialect"), &dialect);
            }
            "localfile" => self.file_path(&node, properties, access)?,
            "remotefile" => {
                self.class(&node, &format!("{DCAT}Distribution"));
                self.triple(&node, &format!("{DCAT}downloadURL"), &absolute_iri(access)?);
            }
            "sparql" => self.endpoint(&node, access, "SPARQL11Query")?,
            "wot" => {
                node = wot
                    .clone()
                    .ok_or("missing Web of Things property affordance")?
            }
            database => {
                self.class(&node, &format!("{D2RQ}Database"));
                self.triple(&node, &format!("{D2RQ}jdbcDSN"), &literal(access));
                let driver = match database {
                    "mysql" => Some("com.mysql.cj.jdbc.Driver"),
                    "postgresql" => Some("org.postgresql.Driver"),
                    "mssql" => Some("com.microsoft.sqlserver.jdbc.SQLServerDriver"),
                    "oracle" => Some("oracle.jdbc.driver.OracleDriver"),
                    "db2" => Some("com.ibm.db2.jcc.DB2Driver"),
                    _ => None,
                };
                if let Some(driver) = driver {
                    self.triple(&node, &format!("{D2RQ}jdbcDriver"), &literal(driver));
                } else {
                    self.warn(format!("unknown database type {database:?}"));
                }
                if let Some(credentials) = get(properties, "credentials") {
                    let credentials =
                        self.keys(credentials, "credentials", &["username", "password"])?;
                    for key in ["username", "password"] {
                        if let Some(value) = property(&credentials, key)? {
                            self.triple(&node, &format!("{D2RQ}{key}"), &literal(value));
                        }
                    }
                }
            }
        }
        self.io_options(&node, properties)?;
        if let Some(nulls) = get(properties, "nullValues") {
            for null in nulls.items() {
                if *null == Value::Null {
                    self.warn("YAML null in nullValues; quote the value to use it as text");
                } else {
                    self.rml(&node, "null", &literal(null.text("nullValues value")?));
                }
            }
        }
        self.rml(logical, "source", &node);
        if let Some(namespaces) = get(properties, "namespaces") {
            if *formulation != "XPath" {
                return error("namespaces require the XPath reference formulation");
            }
            let reference = self.node();
            self.class(logical, &format!("{RML}LogicalSource"));
            self.class(&reference, &format!("{RML}XPathReferenceFormulation"));
            for (prefix, namespace) in namespaces.map("namespaces")? {
                let node = self.node();
                self.class(&node, &format!("{RML}Namespace"));
                self.rml(&node, "namespacePrefix", &literal(prefix));
                self.rml(
                    &node,
                    "namespaceURL",
                    &literal(namespace.text("XML namespace")?),
                );
                self.rml(&reference, "namespace", &node);
            }
            self.rml(logical, "referenceFormulation", &reference);
        } else {
            self.rml(logical, "referenceFormulation", &vocabulary(formulation));
        }
        if let Some(iterator) = property(properties, "iterator")? {
            self.rml(logical, "iterator", &literal(iterator));
        }
        Ok(())
    }

    fn file_path(&mut self, node: &str, map: &Map, access: &str) -> Result<()> {
        let root = match property(map, "root")?.unwrap_or("mapping") {
            "mapping" => "MappingDirectory",
            "cwd" => "CurrentWorkingDirectory",
            root => return error(format!("unknown path root {root:?}")),
        };
        self.class(node, &format!("{RML}FilePath"));
        self.rml(node, "path", &literal(access));
        self.rml(node, "root", &vocabulary(root));
        Ok(())
    }

    fn io_options(&mut self, node: &str, map: &Map) -> Result<()> {
        if let Some(encoding) = property(map, "encoding")? {
            let encoding = match encoding {
                "utf-8" => "UTF-8",
                "utf-16" => "UTF-16",
                _ => return error(format!("unknown encoding {encoding:?}")),
            };
            self.rml(node, "encoding", &vocabulary(encoding));
        }
        if let Some(compression) = property(map, "compression")? {
            match compression {
                "gzip" | "zip" | "targz" | "tarxz" => {
                    self.rml(node, "compression", &vocabulary(compression))
                }
                _ => return error(format!("unknown compression {compression:?}")),
            }
        }
        Ok(())
    }

    fn endpoint(&mut self, node: &str, access: &str, language: &str) -> Result<()> {
        self.class(node, &format!("{SD}Service"));
        self.triple(node, &format!("{SD}endpoint"), &absolute_iri(access)?);
        self.triple(
            node,
            &format!("{SD}supportedLanguage"),
            &iri(&format!("{SD}{language}")),
        );
        Ok(())
    }

    fn thing(&mut self, properties: &Map, access: &str) -> Result<String> {
        let index = self
            .source_owner
            .as_ref()
            .and_then(|owner| self.thing_indices.get_mut(owner))
            .and_then(Iterator::next)
            .ok_or("cannot identify Web of Things source in declaration order")?;
        let thing = self.rule(&format!("wot_{index}"))?;
        let affordance = self.rule(&format!("propertyAffordance_{index}"))?;
        let form = self.node();
        self.class(&thing, &format!("{TD}Thing"));
        self.class(&affordance, &format!("{TD}PropertyAffordance"));
        self.class(&form, &format!("{TD}Form"));
        self.triple(&thing, &format!("{TD}hasPropertyAffordance"), &affordance);
        self.triple(&affordance, &format!("{TD}hasForm"), &form);
        self.triple(&form, &format!("{HCTL}hasTarget"), &literal(access));
        let content = required(properties, "contentType")?.text("contentType")?;
        self.triple(&form, &format!("{HCTL}forContentType"), &literal(content));
        let operation = match required(properties, "operationType")?.text("operationType")? {
            "read" => "readproperty",
            "write" => "writeproperty",
            operation => return error(format!("unknown Web of Things operation {operation:?}")),
        };
        self.triple(
            &form,
            &format!("{HCTL}hasOperationType"),
            &iri(&format!("{TD}{operation}")),
        );
        if let Some(security) = get(properties, "security") {
            for entry in security.items() {
                let map = if entry.as_str() == Some("none") {
                    vec![("type".into(), Value::string("none"))]
                } else {
                    self.keys(
                        entry,
                        "Web of Things security",
                        &["type", "in", "name", "value"],
                    )?
                };
                let node = self.node();
                let kind = match required(&map, "type")?.text("security type")? {
                    "none" => "NoSecurityScheme",
                    "apikey" => "APISecurityScheme",
                    other => {
                        return error(format!("unknown Web of Things security type {other:?}"));
                    }
                };
                self.class(&node, &format!("{SECURITY}{kind}"));
                for (key, predicate) in [("in", "in"), ("name", "name"), ("value", "value")] {
                    if let Some(value) = property(&map, key)? {
                        self.triple(&node, &format!("{SECURITY}{predicate}"), &literal(value));
                    }
                }
                self.triple(&thing, &format!("{TD}hasSecurityConfiguration"), &node);
            }
        }
        Ok(affordance)
    }

    pub(crate) fn add_targets(&mut self, node: &str, value: Option<&Value>) -> Result<()> {
        if let Some(value) = value {
            for value in descriptions(value, |name| self.targets.contains_key(name)) {
                let target = if let Some(name) = value.as_str().filter(|text| !text.contains('~')) {
                    self.targets
                        .get(name)
                        .ok_or_else(|| format!("undefined target {name:?}"))?
                        .clone()
                } else {
                    let target = self.node();
                    self.target(value, &target)?;
                    target
                };
                self.rml(node, "logicalTarget", &target);
            }
        }
        Ok(())
    }

    pub(crate) fn target(&mut self, value: &Value, id: &str) -> Result<()> {
        let properties = if matches!(value, Value::Map(_)) {
            self.keys(
                value,
                "target",
                &[
                    "access",
                    "type",
                    "serialization",
                    "compression",
                    "root",
                    "encoding",
                    "mode",
                ],
            )?
        } else {
            let [access, rest @ ..] = value.items() else {
                return error("target shortcut requires access");
            };
            if rest.len() > 2 {
                return error("target shortcut has more than three elements");
            }
            let access = access.text("target access")?;
            let mut map = Vec::new();
            if let Some((path, kind)) = access
                .rsplit_once('~')
                .filter(|(_, suffix)| !suffix.contains(['/', '.']))
            {
                map.push(("access".into(), Value::string(path)));
                map.push(("type".into(), Value::string(kind)));
            } else {
                map.push(("access".into(), Value::string(access)));
            }
            for (key, part) in ["serialization", "compression"].into_iter().zip(rest) {
                map.push((key.into(), part.clone()));
            }
            map
        };
        let access = required(&properties, "access")?.text("target access")?;
        if access.is_empty() {
            return error("target access is empty");
        }
        let node = self.node();
        let kind = property(&properties, "type")?.unwrap_or("localfile");
        match kind {
            "localfile" => self.file_path(&node, &properties, access)?,
            "sparql" | "sd" => self.endpoint(&node, access, "SPARQL11Update")?,
            _ => return error(format!("unknown target type {kind:?}")),
        }
        self.io_options(&node, &properties)?;
        if let Some(mode) = property(&properties, "mode")? {
            let mode = match mode {
                "write" => "Write",
                "append" => "Append",
                "read" => "Read",
                "readwrite" => "ReadWrite",
                "writeread" => "WriteRead",
                "appendread" => "AppendRead",
                _ => return error(format!("unknown target mode {mode:?}")),
            };
            self.rml(&node, "mode", &vocabulary(mode));
        }
        let format = match property(&properties, "serialization")? {
            Some(serialization) => {
                FORMATS
                    .iter()
                    .find(|(name, _, _)| *name == serialization)
                    .ok_or_else(|| format!("unknown serialization {serialization:?}"))?
                    .1
            }
            None if kind == "localfile" => {
                let mut path = access;
                if let Some((before, ext)) = path
                    .rsplit_once('.')
                    .filter(|(_, ext)| matches!(*ext, "gz" | "zip" | "tgz" | "xz" | "txz"))
                {
                    path = if matches!(ext, "gz" | "xz") {
                        before.strip_suffix(".tar").unwrap_or(before)
                    } else {
                        before
                    };
                }
                path.rsplit_once('.')
                    .and_then(|(_, ext)| FORMATS.iter().find(|(_, _, suffix)| *suffix == Some(ext)))
                    .map_or("N-Quads", |(_, format, _)| *format)
            }
            None => "N-Quads",
        };
        self.rml(
            id,
            "serialization",
            &iri(&format!("http://www.w3.org/ns/formats/{format}")),
        );
        self.rml(id, "target", &node);
        Ok(())
    }

    fn view(&mut self, value: &Value, id: &str) -> Result<()> {
        let view = self.keys(
            value,
            "logical view",
            &["viewOn", "fields", "leftJoin", "innerJoin", "annotations"],
        )?;
        let sources = self.resolve_sources(required(&view, "viewOn")?)?;
        let [source] = sources.as_slice() else {
            return error("viewOn requires exactly one source");
        };
        let source = self.source_node(source)?;
        self.rml(id, "viewOn", &source);
        self.fields(id, required(&view, "fields")?, false)?;
        for key in ["leftJoin", "innerJoin"] {
            if let Some(joins) = get(&view, key) {
                for join in joins.sequence(key)? {
                    let join = self.keys(join, "view join", &["parent", "conditions", "fields"])?;
                    let parent = self
                        .view_definition(required(&join, "parent")?.text("parent view")?)?
                        .0;
                    let parent = self.named_source(&parent)?;
                    let node = self.node();
                    self.rml(&node, "parentLogicalView", &parent[0]);
                    self.add_joins(&node, Some(required(&join, "conditions")?), false)?;
                    self.fields(&node, required(&join, "fields")?, true)?;
                    self.rml(id, key, &node);
                }
            }
        }
        if let Some(annotations) = get(&view, "annotations") {
            self.annotations(id, value, annotations)?;
        }
        Ok(())
    }

    fn fields(&mut self, parent: &str, fields: &Value, joined: bool) -> Result<()> {
        let fields = fields.map("view fields")?;
        if fields.is_empty() {
            return error("view or join requires fields");
        }
        for (name, value) in fields {
            if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
                return error(format!("view field {name:?} is not alphanumeric"));
            }
            let map = if matches!(value, Value::Map(_)) {
                self.keys(
                    value,
                    "view field",
                    &[
                        "value",
                        "fields",
                        "iterator",
                        "referenceFormulation",
                        "function",
                        "parameters",
                        "return",
                    ],
                )?
            } else {
                vec![("value".into(), value.clone())]
            };
            let function = get(&map, "function").map(|_| {
                Value::Map(
                    map.iter()
                        .filter(|(key, _)| {
                            matches!(key.as_str(), "function" | "parameters" | "return")
                        })
                        .cloned()
                        .collect(),
                )
            });
            let explicit_value = get(&map, "value").filter(|value| **value != Value::Null);
            if explicit_value.is_some() && function.is_some() {
                return error("view field cannot have both value and function");
            }
            if function.is_none()
                && (get(&map, "parameters").is_some() || get(&map, "return").is_some())
            {
                return error("field parameters and return require a function");
            }
            let expression = explicit_value.or(function.as_ref());
            let nested = get(&map, "fields");
            if expression.is_none() && nested.is_none()
                || joined && (expression.is_none() || nested.is_some())
            {
                return error(format!(
                    "invalid value or nested fields on view field {name:?}"
                ));
            }
            let node = self.node();
            self.rml(&node, "fieldName", &literal(name));
            if let Some(expression) = expression {
                self.class(&node, &format!("{RML}ExpressionField"));
                self.field_expression(&node, expression)?;
            } else {
                self.class(&node, &format!("{RML}IterableField"));
                if let Some(iterator) = property(&map, "iterator")? {
                    self.rml(&node, "iterator", &literal(iterator));
                }
                if let Some(formulation) = property(&map, "referenceFormulation")? {
                    self.rml(
                        &node,
                        "referenceFormulation",
                        &vocabulary(reference_formulation(formulation)?),
                    );
                }
            }
            if let Some(nested) = nested {
                self.fields(&node, nested, false)?;
            }
            self.rml(parent, "field", &node);
        }
        Ok(())
    }

    fn view_definition(&self, name: &str) -> Result<(String, Value)> {
        let definition = get(&self.source_definitions, name)
            .filter(|value| is_view(value))
            .ok_or_else(|| format!("undefined logical view {name:?}"))?;
        Ok((name.into(), definition.clone()))
    }

    fn annotations(&mut self, node: &str, view: &Value, annotations: &Value) -> Result<()> {
        let mut primary = false;
        for annotation in annotations.sequence("annotations")? {
            let annotation = self.keys(
                annotation,
                "annotation",
                &[
                    "iriSafe",
                    "notNull",
                    "unique",
                    "primaryKey",
                    "inclusion",
                    "foreignKey",
                    "targetView",
                    "targetFields",
                ],
            )?;
            let mut kinds = annotation
                .iter()
                .filter(|(key, _)| !matches!(key.as_str(), "targetView" | "targetFields"));
            let Some((kind, fields)) = kinds.next().filter(|_| kinds.next().is_none()) else {
                return error("annotation requires exactly one annotation key");
            };
            let kind = kind.as_str();
            let class = match kind {
                "iriSafe" => "IriSafeAnnotation",
                "notNull" => "NotNullAnnotation",
                "unique" => "UniqueAnnotation",
                "primaryKey" if !primary => {
                    primary = true;
                    "PrimaryKeyAnnotation"
                }
                "primaryKey" => return error("view has more than one primaryKey annotation"),
                "inclusion" => "InclusionDependencyAnnotation",
                "foreignKey" => "ForeignKeyAnnotation",
                _ => unreachable!(),
            };
            let fields = names(fields, "annotation field")?;
            validate_fields(view, &fields)?;
            let id = self.node();
            self.class(&id, &format!("{RML}{class}"));
            let list = self.list(fields.iter().map(|name| literal(name)));
            self.rml(&id, "onFields", &list);
            if matches!(kind, "inclusion" | "foreignKey") {
                let (target, definition) =
                    self.view_definition(required(&annotation, "targetView")?.text("targetView")?)?;
                let targets = names(
                    required(&annotation, "targetFields")?,
                    "annotation target field",
                )?;
                validate_fields(&definition, &targets)?;
                if fields.len() != targets.len() {
                    return error("annotation targetFields and onFields must have the same length");
                }
                if kind == "foreignKey" {
                    let view = definition.map("target view")?;
                    let annotations = get(view, "annotations")
                        .map(|value| value.sequence("annotations"))
                        .transpose()?
                        .unwrap_or(&[]);
                    let mut unique = false;
                    for annotation in annotations {
                        let map = annotation.map("target annotation")?;
                        for key in ["primaryKey", "unique"] {
                            if let Some(fields) = get(map, key) {
                                let key_fields = names(fields, "unique target fields")?;
                                unique |= key_fields.len() == targets.len()
                                    && key_fields.iter().all(|field| targets.contains(field));
                            }
                        }
                    }
                    if !unique {
                        return error(
                            "foreignKey requires a unique or primaryKey annotation on its target fields",
                        );
                    }
                }
                let target_id = self.existing_rule_id(&target)?;
                self.rml(&id, "targetView", &target_id);
                let list = self.list(targets.iter().map(|name| literal(name)));
                self.rml(&id, "targetFields", &list);
            } else if get(&annotation, "targetView").is_some()
                || get(&annotation, "targetFields").is_some()
            {
                return error("only inclusion and foreignKey accept target fields");
            }
            self.rml(node, "structuralAnnotation", &id);
        }
        Ok(())
    }
}

fn is_view(value: &Value) -> bool {
    matches!(value, Value::Map(map) if get(map, "viewOn").is_some())
}

fn validate_fields(view: &Value, fields: &[String]) -> Result<()> {
    fn has_field(fields: &Value, name: &str) -> bool {
        let Ok(fields) = fields.map("view fields") else {
            return false;
        };
        if let Some((parent, child)) = name.split_once('.') {
            return matches!(get(fields, parent), Some(Value::Map(map)) if get(map, "fields").is_some_and(|fields| has_field(fields, child)));
        }
        get(fields, name).is_some()
    }
    let view = view.map("view")?;
    for name in fields {
        let direct = get(view, "fields").is_some_and(|fields| has_field(fields, name));
        let joined = ["leftJoin", "innerJoin"].iter().filter_map(|key| get(view, key))
            .flat_map(Value::items)
            .any(|join| matches!(join, Value::Map(map) if get(map, "fields").is_some_and(|fields| has_field(fields, name))));
        if !direct && !joined {
            return error(format!("annotation refers to unknown view field {name:?}"));
        }
    }
    Ok(())
}

fn source_kind<'a>(map: &'a Map, access: &str) -> Result<&'a str> {
    Ok(property(map, "type")?.unwrap_or_else(|| {
        if access.starts_with("http://") || access.starts_with("https://") {
            "remotefile"
        } else {
            "localfile"
        }
    }))
}

fn descriptions(value: &Value, known: impl Fn(&str) -> bool) -> &[Value] {
    if let Value::List(values) = value
        && values.iter().all(|item| item.as_str().is_some())
        && values
            .iter()
            .any(|item| item.as_str().is_some_and(|s| !s.contains('~') && !known(s)))
    {
        return std::slice::from_ref(value);
    }
    value.items()
}

fn reference_formulation(name: &str) -> Result<&'static str> {
    match name {
        "csv" => Ok("CSV"),
        "jsonpath" => Ok("JSONPath"),
        "xpath" => Ok("XPath"),
        "sql2008query" => Ok("SQL2008Query"),
        "sql2008table" => Ok("SQL2008Table"),
        "css3" => Ok("CSS3"),
        "sparqlcsv" => Ok("SPARQLCSV"),
        _ => error(format!("unknown reference formulation {name:?}")),
    }
}

const FORMATS: &[(&str, &str, Option<&str>)] = &[
    ("nquads", "N-Quads", Some("nq")),
    ("jsonld", "JSON-LD", Some("jsonld")),
    ("n3", "N3", Some("n3")),
    ("ntriples", "N-Triples", Some("nt")),
    ("ldpatch", "LD_Patch", None),
    ("microdata", "microdata", None),
    ("owlxml", "OWL_XML", Some("owx")),
    ("owlfunctional", "OWL_Functional", Some("ofn")),
    ("owlmanchester", "OWL_Manchester", Some("omn")),
    ("powder", "POWDER", None),
    ("powder-s", "POWDER-S", None),
    ("prov-n", "PROV-N", Some("provn")),
    ("prov-xml", "PROV-XML", Some("provx")),
    ("rdfa", "RDFa", None),
    ("rdfjson", "RDF_JSON", Some("rj")),
    ("rdfxml", "RDF_XML", Some("rdf")),
    ("rifxml", "RIF_XML", None),
    ("sparqlxml", "SPARQL_Results_XML", Some("srx")),
    ("sparqljson", "SPARQL_Results_JSON", Some("srj")),
    ("sparqlcsv", "SPARQL_Results_CSV", None),
    ("sparqltsv", "SPARQL_Results_TSV", None),
    ("turtle", "Turtle", Some("ttl")),
    ("trig", "TriG", Some("trig")),
];
