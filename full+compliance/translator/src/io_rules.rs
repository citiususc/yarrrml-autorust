use super::*;

const CSVW: &str = "http://www.w3.org/ns/csvw#";
const D2RQ: &str = "http://www.wiwiss.fu-berlin.de/suhl/bizer/D2RQ/0.1#";
const TD: &str = "https://www.w3.org/2019/wot/td#";
const HCTL: &str = "https://www.w3.org/2019/wot/hypermedia#";
const SEC: &str = "https://www.w3.org/2019/wot/security#";

fn vocabulary(namespace: &str, name: &str) -> NamedNode {
    iri(&format!("{namespace}{name}"))
}

fn formulation(value: &str) -> Result<&'static str> {
    Ok(match value {
        "csv" => "CSV",
        "jsonpath" => "JSONPath",
        "xpath" => "XPath",
        "sql2008query" => "SQL2008Query",
        "sql2008table" => "SQL2008Table",
        "css3" => "CSS3",
        "sparqlcsv" => "SPARQLCSV",
        _ => return Err(format!("unknown reference formulation {value:?}")),
    })
}

fn source_shortcut(v: &Value) -> Result<Value> {
    if matches!(v, Value::Map(_)) {
        return Ok(v.clone());
    }
    let parts = v.items();
    if !(1..=2).contains(&parts.len()) {
        return Err("source shortcut requires access and an optional iterator".into());
    }
    let access = parts[0].required("source access")?;
    let (path, form) = access.rsplit_once('~').unwrap_or((access, ""));
    let mut keys = vec![("access".into(), Value::string(path))];
    if path != access {
        keys.push(("referenceFormulation".into(), Value::string(form)));
    }
    if let Some(iterator) = parts.get(1) {
        keys.push(("iterator".into(), iterator.clone()));
    }
    Ok(Value::Map(keys))
}

fn source_list(v: &Value) -> &[Value] {
    if let Value::List(items) = v {
        let shortcut = items.len() <= 2
            && items
                .first()
                .and_then(Value::text)
                .is_some_and(|s| s.contains('~'))
            && items
                .get(1)
                .is_none_or(|v| v.text().is_some_and(|s| !s.contains('~')));
        if shortcut {
            return std::slice::from_ref(v);
        }
    }
    v.optional_items()
}

fn extension(path: &str) -> &str {
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .rsplit_once('.')
        .map_or("", |(_, ext)| ext)
}

const SERIALIZATIONS: &[(&str, &str, &str)] = &[
    ("nquads", "N-Quads", "nq"),
    ("jsonld", "JSON-LD", "jsonld"),
    ("n3", "N3", "n3"),
    ("ntriples", "N-Triples", "nt"),
    ("ldpatch", "LD_Patch", ""),
    ("microdata", "microdata", ""),
    ("owlxml", "OWL_XML", "owx"),
    ("owlfunctional", "OWL_Functional", "ofn"),
    ("owlmanchester", "OWL_Manchester", "omn"),
    ("powder", "POWDER", ""),
    ("powder-s", "POWDER-S", ""),
    ("prov-n", "PROV-N", "provn"),
    ("prov-xml", "PROV-XML", "provx"),
    ("rdfa", "RDFa", ""),
    ("rdfjson", "RDF_JSON", "rj"),
    ("rdfxml", "RDF_XML", "rdf"),
    ("rifxml", "RIF_XML", ""),
    ("sparqlxml", "SPARQL_Results_XML", "srx"),
    ("sparqljson", "SPARQL_Results_JSON", "srj"),
    ("sparqlcsv", "SPARQL_Results_CSV", ""),
    ("sparqltsv", "SPARQL_Results_TSV", ""),
    ("turtle", "Turtle", "ttl"),
    ("trig", "TriG", "trig"),
];

fn target_shortcut(v: &Value) -> Result<Value> {
    if matches!(v, Value::Map(_)) {
        return Ok(v.clone());
    }
    let parts = v.items();
    if !(1..=3).contains(&parts.len()) {
        return Err(
            "target shortcut needs access and optionally serialization and compression".into(),
        );
    }
    let path = parts[0].required("target access")?;
    let split = path
        .rsplit_once('~')
        .filter(|(_, ty)| !ty.contains(['/', '.']));
    let mut keys = vec![(
        "access".into(),
        Value::string(split.map_or(path, |(access, _)| access)),
    )];
    if let Some((_, ty)) = split {
        keys.push(("type".into(), Value::string(ty)));
    }
    for (key, value) in ["serialization", "compression"]
        .into_iter()
        .zip(&parts[1..])
    {
        keys.push((key.into(), value.clone()));
    }
    Ok(Value::Map(keys))
}

impl Compiler {
    pub fn io_definitions(&mut self, doc: &Value) -> Result<()> {
        let sources = get(doc, "sources");
        let targets = get(doc, "targets");
        for (value, label) in [(sources, "sources"), (targets, "targets")] {
            if !matches!(value, Value::Map(_) | Value::Null) {
                return Err(format!("root {label} must be a mapping"));
            }
        }
        for (name, value) in sources.entries() {
            let source = source_shortcut(value)?;
            let count = if source.get("viewOn").is_some() {
                1
            } else {
                source.at("access").items().len()
            };
            if count == 0 {
                return Err("source access requires at least one path".into());
            }
            let mut ids = Vec::new();
            for i in 0..count {
                ids.push(self.named(&indexed(name, i, count))?);
            }
            self.source_rules.insert(name.clone(), ids);
            self.source_defs.push((name.clone(), source));
        }
        for (name, value) in targets.entries() {
            let node = self.named(name)?;
            self.target(&node, value)?;
            self.targets.insert(name.clone(), node);
        }
        Ok(())
    }

    pub fn write_named_sources(&mut self) -> Result<()> {
        for (name, value) in self.source_defs.clone() {
            let nodes = self.source_rules[&name].clone();
            self.write_source(&value, &nodes, true)?;
        }
        Ok(())
    }

    pub fn mapping_sources(&mut self, value: &Value) -> Result<Vec<Option<NamedOrBlankNode>>> {
        let mut sources = Vec::new();
        let listed = if let Value::List(items) = value {
            if items
                .get(1)
                .and_then(Value::text)
                .is_some_and(|s| self.source_rules.contains_key(s))
            {
                items
            } else {
                source_list(value)
            }
        } else {
            source_list(value)
        };
        for source in listed {
            sources.extend(self.source_reference(source)?.into_iter().map(Some));
        }
        if sources.is_empty() {
            sources.push(None);
        }
        Ok(sources)
    }

    fn source_reference(&mut self, value: &Value) -> Result<Vec<NamedOrBlankNode>> {
        if let Some(name) = value.text().filter(|s| !s.contains('~')) {
            return self
                .source_rules
                .get(name)
                .cloned()
                .ok_or_else(|| format!("undefined source {name:?}"));
        }
        let source = source_shortcut(value)?;
        let count = if source.get("viewOn").is_some() {
            1
        } else {
            source.at("access").items().len()
        };
        if count == 0 {
            return Err("source access requires at least one path".into());
        }
        let nodes: Vec<_> = (0..count).map(|_| self.new_blank()).collect();
        if self.source_depth > 128 {
            return Err("source nesting exceeds 128 levels".into());
        }
        self.source_depth += 1;
        let result = self.write_source(&source, &nodes, false);
        self.source_depth -= 1;
        result?;
        Ok(nodes)
    }

    fn write_source(
        &mut self,
        value: &Value,
        nodes: &[NamedOrBlankNode],
        named: bool,
    ) -> Result<()> {
        if value.get("viewOn").is_some() {
            return self.view(&nodes[0], value);
        }
        self.validate_keys(
            value,
            &[
                "access",
                "type",
                "referenceFormulation",
                "iterator",
                "namespaces",
                "delimiter",
                "encoding",
                "compression",
                "nullValues",
                "root",
                "credentials",
                "contentType",
                "operationType",
                "security",
            ],
            "source",
        );
        let mut previous = None;
        for (node, access) in nodes.iter().zip(value.at("access").items()) {
            let access = access.required("source access")?;
            let ty = value.at("type").text().unwrap_or_else(|| {
                if access.starts_with("http://") || access.starts_with("https://") {
                    "remotefile"
                } else if let Some(jdbc) = access.strip_prefix("jdbc:") {
                    jdbc.split(':').next().unwrap_or("database")
                } else {
                    "localfile"
                }
            });
            let database = !matches!(ty, "localfile" | "remotefile" | "sparql" | "sd" | "wot");
            let form = value
                .at("referenceFormulation")
                .text()
                .or_else(|| {
                    if database {
                        Some("sql2008query")
                    } else if matches!(ty, "sparql" | "sd") {
                        Some("sparqlcsv")
                    } else {
                        match extension(access.split(['?', '#']).next().unwrap_or(access)) {
                            "csv" => Some("csv"),
                            "json" => Some("jsonpath"),
                            "xml" => Some("xpath"),
                            _ => None,
                        }
                    }
                })
                .ok_or_else(|| {
                    format!("no reference formulation specified or derivable for {access:?}")
                })?;
            if previous.is_some_and(|p| p != form) {
                return Err("source access values have different reference formulations".into());
            }
            previous = Some(form);
            if named {
                self.kind(node, "LogicalSource");
            }
            let details = if ty == "wot" {
                self.wot(value, access)?
            } else {
                self.new_blank()
            };
            if database {
                self.triple(&details, rdf("type"), vocabulary(D2RQ, "Database"));
                self.triple(&details, vocabulary(D2RQ, "jdbcDSN"), literal(access));
                let driver = match ty {
                    "mysql" => Some("com.mysql.cj.jdbc.Driver"),
                    "postgresql" => Some("org.postgresql.Driver"),
                    "mssql" => Some("com.microsoft.sqlserver.jdbc.SQLServerDriver"),
                    "oracle" => Some("oracle.jdbc.driver.OracleDriver"),
                    "db2" => Some("com.ibm.db2.jcc.DB2Driver"),
                    _ => None,
                };
                if let Some(driver) = driver {
                    self.triple(&details, vocabulary(D2RQ, "jdbcDriver"), literal(driver));
                } else {
                    self.warn(format!("unknown database type {ty:?}"));
                }
                let credentials = value.at("credentials");
                for key in ["username", "password"] {
                    if let Some(v) = credentials.at(key).text() {
                        self.triple(&details, vocabulary(D2RQ, key), literal(v));
                    }
                }
            } else if ty == "localfile" {
                let delimiter = value.at("delimiter").text().unwrap_or(",");
                if form == "csv" && delimiter != "," {
                    self.kind(&details, "Source");
                    self.triple(&details, rdf("type"), vocabulary(CSVW, "Table"));
                    self.triple(&details, vocabulary(CSVW, "url"), literal(access));
                    let dialect = self.new_blank();
                    self.triple(&dialect, rdf("type"), vocabulary(CSVW, "Dialect"));
                    self.triple(&dialect, vocabulary(CSVW, "delimiter"), literal(delimiter));
                    self.triple(&details, vocabulary(CSVW, "dialect"), dialect);
                } else {
                    self.file_path(&details, access, value)?;
                }
            } else if matches!(ty, "sparql" | "sd") {
                self.sparql(&details, access, "SPARQL11Query");
            } else if ty == "remotefile" {
                self.kind(&details, "Source");
                self.add(&details, "path", literal(access));
                self.warn("remote-file access has no prescribed RML representation");
            }
            self.file_options(&details, value)?;
            if let Some(nulls) = property(value, "nullValues") {
                for null in nulls.items() {
                    if let Some(text) = null.text() {
                        self.add(&details, "null", literal(text));
                    } else {
                        self.warn("YAML null in nullValues is ignored");
                    }
                }
            }
            self.add(node, "source", details);
            let namespaces = value.at("namespaces");
            let formulation_node = if namespaces.null() {
                rml(formulation(form)?).into()
            } else {
                if form != "xpath" {
                    return Err("namespaces require XPath reference formulation".into());
                }
                if !matches!(namespaces, Value::Map(_)) {
                    return Err("namespaces must be a YAML mapping".into());
                }
                let ns_form = self.new_blank();
                self.kind(&ns_form, "XPathReferenceFormulation");
                for (prefix, uri) in namespaces.entries() {
                    let ns = self.new_blank();
                    self.kind(&ns, "Namespace");
                    self.add(&ns, "namespacePrefix", literal(prefix));
                    self.add(&ns, "namespaceURL", literal(uri.required("namespace URL")?));
                    self.add(&ns_form, "namespace", ns);
                }
                ns_form
            };
            self.add(node, "referenceFormulation", formulation_node);
            if form != "csv" {
                if let Some(iterator) = value.at("iterator").text() {
                    self.add(node, "iterator", literal(iterator));
                }
            }
        }
        Ok(())
    }

    fn file_path(&mut self, node: &NamedOrBlankNode, access: &str, value: &Value) -> Result<()> {
        let root = match value.at("root").text().unwrap_or("mapping") {
            "mapping" => "MappingDirectory",
            "cwd" => "CurrentWorkingDirectory",
            root => return Err(format!("invalid file root {root:?}")),
        };
        self.kind(node, "FilePath");
        self.add(node, "path", literal(access));
        self.add(node, "root", rml(root));
        Ok(())
    }

    fn file_options(&mut self, node: &NamedOrBlankNode, value: &Value) -> Result<()> {
        if let Some(encoding) = value.at("encoding").text() {
            let encoding = match encoding {
                "utf-8" => "UTF-8",
                "utf-16" => "UTF-16",
                _ => return Err(format!("invalid encoding {encoding:?}")),
            };
            self.add(node, "encoding", rml(encoding));
        }
        if let Some(compression) = value.at("compression").text() {
            if !["gzip", "zip", "targz", "tarxz"].contains(&compression) {
                return Err(format!("unknown compression {compression:?}"));
            }
            self.add(node, "compression", rml(compression));
        }
        Ok(())
    }

    fn sparql(&mut self, node: &NamedOrBlankNode, access: &str, language: &str) {
        self.triple(node, rdf("type"), vocabulary(SD, "Service"));
        self.triple(
            node,
            vocabulary(SD, "supportedLanguage"),
            vocabulary(SD, language),
        );
        self.triple(node, vocabulary(SD, "endpoint"), iri(access));
    }

    fn target(&mut self, node: &NamedOrBlankNode, value: &Value) -> Result<()> {
        let value = target_shortcut(value)?;
        self.validate_keys(
            &value,
            &[
                "type",
                "access",
                "serialization",
                "compression",
                "encoding",
                "mode",
                "root",
            ],
            "target",
        );
        let access = value.at("access").required("target access")?;
        let ty = value.at("type").text().unwrap_or("localfile");
        let format = if let Some(name) = value.at("serialization").text() {
            SERIALIZATIONS
                .iter()
                .find(|f| f.0 == name)
                .ok_or_else(|| format!("invalid serialization {name:?}"))?
        } else {
            let path = [".tar.gz", ".tar.xz", ".tgz", ".txz", ".gz", ".zip", ".xz"]
                .iter()
                .find_map(|suffix| access.strip_suffix(suffix))
                .unwrap_or(access);
            let ext = extension(path);
            SERIALIZATIONS
                .iter()
                .find(|f| ty == "localfile" && !ext.is_empty() && f.2 == ext)
                .unwrap_or(&SERIALIZATIONS[0])
        };
        self.kind(node, "LogicalTarget");
        self.add(
            node,
            "serialization",
            vocabulary("http://www.w3.org/ns/formats/", format.1),
        );
        let details = self.new_blank();
        match ty {
            "localfile" => self.file_path(&details, access, &value)?,
            "sparql" | "sd" => self.sparql(&details, access, "SPARQL11Update"),
            _ => return Err(format!("invalid target type {ty:?}")),
        }
        let mode = value.at("mode").text();
        if let Some(mode) = mode {
            let name = match mode {
                "write" => "Write",
                "read" => "Read",
                "append" => "Append",
                "readwrite" => "ReadWrite",
                "writeread" => "WriteRead",
                "appendread" => "AppendRead",
                _ => return Err(format!("invalid target mode {mode:?}")),
            };
            self.add(&details, "mode", rml(name));
        }
        if value.at("encoding").text() == Some("utf-16")
            && matches!(format.0, "nquads" | "ntriples" | "jsonld")
        {
            self.warn(format!("utf-16 may be incompatible with {}", format.1));
        }
        if matches!(mode, Some("append" | "appendread"))
            && matches!(format.0, "jsonld" | "rdfxml" | "rdfjson")
        {
            self.warn(format!("append mode may produce invalid {}", format.1));
        }
        self.file_options(&details, &value)?;
        self.add(node, "target", details);
        Ok(())
    }

    pub fn term_targets(&mut self, value: &Value) -> Result<Vec<NamedOrBlankNode>> {
        let mut nodes = Vec::new();
        let grouped = matches!(value,Value::List(items) if !items.is_empty()
            && items.iter().all(|v| v.text().is_some())
            && items.iter().any(|v| v.text().is_some_and(|s| !s.contains('~') && !self.targets.contains_key(s))));
        let values = if grouped {
            std::slice::from_ref(value)
        } else {
            value.optional_items()
        };
        for v in values {
            if let Some(s) = v.text() {
                if let Some(node) = self.targets.get(s) {
                    nodes.push(node.clone());
                    continue;
                }
                if !s.contains('~') {
                    return Err(format!("undefined target {s:?}"));
                }
            }
            let node = self.new_blank();
            self.target(&node, v)?;
            nodes.push(node);
        }
        Ok(nodes)
    }

    fn wot(&mut self, value: &Value, access: &str) -> Result<NamedOrBlankNode> {
        let index = self.wot_count;
        self.wot_count += 1;
        let thing = self.named(&format!("wot_{index}"))?;
        let affordance = self.named(&format!("propertyAffordance_{index}"))?;
        let form = self.new_blank();
        self.triple(&thing, rdf("type"), vocabulary(TD, "Thing"));
        self.triple(
            &thing,
            vocabulary(TD, "hasPropertyAffordance"),
            affordance.clone(),
        );
        self.triple(
            &affordance,
            rdf("type"),
            vocabulary(TD, "PropertyAffordance"),
        );
        self.triple(&affordance, vocabulary(TD, "hasForm"), form.clone());
        self.triple(&form, rdf("type"), vocabulary(TD, "Form"));
        self.triple(&form, vocabulary(HCTL, "hasTarget"), literal(access));
        if let Some(content) = value.at("contentType").text() {
            self.triple(&form, vocabulary(HCTL, "forContentType"), literal(content));
        }
        let op = match value.at("operationType").text().unwrap_or("read") {
            "read" => "readproperty",
            "write" => "writeproperty",
            op => return Err(format!("invalid WoT operation {op:?}")),
        };
        self.triple(
            &form,
            vocabulary(HCTL, "hasOperationType"),
            vocabulary(TD, op),
        );
        for scheme in value.at("security").optional_items() {
            let security = self.new_blank();
            let ty = scheme
                .text()
                .or_else(|| scheme.at("type").text())
                .unwrap_or("");
            let kind = match ty {
                "none" => "NoSecurityScheme",
                "apikey" => {
                    self.warn("WoT API key security has no prescribed RML representation");
                    for (key, p) in [("in", "in"), ("name", "name"), ("value", "value")] {
                        if let Some(v) = get(scheme, key).text() {
                            self.triple(&security, vocabulary(SEC, p), literal(v));
                        }
                    }
                    "APISecurityScheme"
                }
                _ => return Err(format!("invalid WoT security type {ty:?}")),
            };
            self.triple(&security, rdf("type"), vocabulary(SEC, kind));
            self.triple(&thing, vocabulary(TD, "hasSecurityConfiguration"), security);
        }
        Ok(affordance)
    }

    fn view(&mut self, node: &NamedOrBlankNode, value: &Value) -> Result<()> {
        self.validate_keys(
            value,
            &["viewOn", "fields", "leftJoin", "innerJoin", "annotations"],
            "view",
        );
        self.kind(node, "LogicalView");
        let view_on = value.at("viewOn");
        if source_list(view_on).len() != 1 {
            return Err("viewOn must describe exactly one source".into());
        }
        let sources = self.source_reference(view_on)?;
        if sources.len() != 1 {
            return Err("viewOn must describe exactly one source".into());
        }
        if matches!(sources[0], NamedOrBlankNode::BlankNode(_)) && view_on.get("viewOn").is_none() {
            self.kind(&sources[0], "LogicalSource");
        }
        self.add(node, "viewOn", sources[0].clone());
        self.fields(node, value.at("fields"), false)?;
        for role in ["leftJoin", "innerJoin"] {
            for join in value.at(role).optional_items() {
                self.validate_keys(join, &["parent", "conditions", "fields"], "view join");
                let child = self.new_blank();
                let parent = join.at("parent").required("view join parent")?;
                let (_, id) = self.view_by_name(parent)?;
                self.add(&child, "parentLogicalView", id);
                let conditions = get(join, "conditions");
                if conditions.optional_items().is_empty() {
                    return Err("view join requires a condition".into());
                }
                self.join_conditions(&child, conditions, false)?;
                self.fields(&child, join.at("fields"), true)?;
                self.add(node, role, child);
            }
        }
        self.annotations(node, value)?;
        Ok(())
    }

    fn view_by_name(&self, name: &str) -> Result<(Value, NamedOrBlankNode)> {
        let view = self
            .source_defs
            .iter()
            .find(|(k, v)| k == name && v.get("viewOn").is_some())
            .ok_or_else(|| format!("undefined logical view {name:?}"))?;
        Ok((view.1.clone(), self.source_rules[name][0].clone()))
    }

    fn fields(&mut self, node: &NamedOrBlankNode, fields: &Value, join: bool) -> Result<()> {
        if fields.entries().is_empty() {
            return Err("view or view join requires fields".into());
        }
        for (name, spec) in fields.entries() {
            if name.is_empty() || !name.chars().all(char::is_alphanumeric) {
                return Err(format!("invalid field name {name:?}"));
            }
            self.validate_keys(
                spec,
                &[
                    "value",
                    "function",
                    "parameters",
                    "return",
                    "iterator",
                    "referenceFormulation",
                    "fields",
                ],
                "view field",
            );
            let field = self.new_blank();
            self.add(&field, "fieldName", literal(name));
            let value = self.term_value(spec);
            let nested = spec.at("fields");
            if join && (!nested.null() || value.null()) {
                return Err("join field requires a value and cannot have nested fields".into());
            }
            if value.null() {
                if nested.null() {
                    return Err("field requires a value or nested fields".into());
                }
                self.kind(&field, "IterableField");
            } else {
                self.kind(&field, "ExpressionField");
                if !get(value, "function").null() {
                    self.function(&field, value, false)?;
                } else {
                    let expression = self.expression(value.required("field value")?)?;
                    self.expression_triple(&field, &expression, literal);
                }
            }
            if let Some(iterator) = spec.at("iterator").text() {
                self.add(&field, "iterator", literal(iterator));
            }
            if let Some(form) = spec.at("referenceFormulation").text() {
                self.add(&field, "referenceFormulation", rml(formulation(form)?));
            }
            if !nested.null() {
                self.fields(&field, nested, false)?;
            }
            self.add(node, "field", field);
        }
        Ok(())
    }

    fn annotations(&mut self, node: &NamedOrBlankNode, view: &Value) -> Result<()> {
        let mut primary = false;
        for annotation in view.at("annotations").optional_items() {
            let mut applicable = [
                ("iriSafe", "IriSafeAnnotation"),
                ("notNull", "NotNullAnnotation"),
                ("unique", "UniqueAnnotation"),
                ("primaryKey", "PrimaryKeyAnnotation"),
                ("inclusion", "InclusionAnnotation"),
                ("foreignKey", "ForeignKeyAnnotation"),
            ]
            .into_iter()
            .filter(|(k, _)| annotation.get(k).is_some());
            let (kind, class) = applicable
                .next()
                .ok_or("structural annotation requires one annotation key")?;
            if applicable.next().is_some() {
                return Err("structural annotation has multiple annotation keys".into());
            }
            if kind == "primaryKey" && std::mem::replace(&mut primary, true) {
                return Err("logical view has multiple primary keys".into());
            }
            let fields = field_names(annotation.at(kind), view)?;
            let ann = self.new_blank();
            self.kind(&ann, class);
            let on = self.list(fields.iter().map(|s| literal(s)).collect());
            self.add(&ann, "onFields", on);
            if matches!(kind, "inclusion" | "foreignKey") {
                let target = annotation
                    .at("targetView")
                    .required("annotation targetView")?;
                let (target_view, target_id) = self.view_by_name(target)?;
                let target_fields = field_names(annotation.at("targetFields"), &target_view)?;
                if fields.len() != target_fields.len() {
                    return Err(
                        "annotation target field count must match source field count".into(),
                    );
                }
                if kind == "foreignKey"
                    && !target_view
                        .at("annotations")
                        .optional_items()
                        .iter()
                        .any(|a| {
                            ["primaryKey", "unique"].into_iter().any(|k| {
                                field_names(a.at(k), &target_view).is_ok_and(|f| f == target_fields)
                            })
                        })
                {
                    return Err(
                        "foreign key target fields require a unique or primary key annotation"
                            .into(),
                    );
                }
                let list = self.list(target_fields.iter().map(|s| literal(s)).collect());
                self.add(&ann, "targetFields", list);
                self.add(&ann, "targetView", target_id);
            }
            self.add(node, "structuralAnnotation", ann);
        }
        Ok(())
    }
}

fn field_names<'v>(fields: &'v Value, view: &Value) -> Result<Vec<&'v str>> {
    let names = fields
        .items()
        .iter()
        .map(|v| v.required("annotation field"))
        .collect::<Result<Vec<_>>>()?;
    if names.is_empty() {
        return Err("annotation needs at least one field".into());
    }
    for name in &names {
        let exists = |fields: &Value| {
            let mut level = fields;
            let mut found = false;
            for step in name.split('.') {
                found = level.get(step).is_some();
                level = level.at(step).at("fields");
            }
            found
        };
        if !exists(view.at("fields"))
            && !["leftJoin", "innerJoin"].iter().any(|role| {
                view.at(role)
                    .optional_items()
                    .iter()
                    .any(|join| exists(join.at("fields")))
            })
        {
            return Err(format!("unknown annotation field {name:?}"));
        }
    }
    Ok(names)
}
