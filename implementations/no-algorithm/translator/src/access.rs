use crate::{
    Compiler, Properties, Result, absolute, blank, error, iri, literal,
    yaml::{Value, map, string},
};

const SOURCE_KEYS: &str = "access type credentials referenceFormulation iterator delimiter encoding compression root nullValues namespaces contentType operationType security";
const TARGET_KEYS: &str = "access type serialization compression encoding mode root";

const FORMATS: &[(&str, &str, &str)] = &[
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

pub fn suffix(text: &str) -> (&str, Option<&str>) {
    if let Some((head, tail)) = text.rsplit_once('~')
        && !tail.is_empty()
        && tail
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
    {
        return (head, Some(tail));
    }
    (text, None)
}

pub fn formulation(name: &str) -> Result<&'static str> {
    match name {
        "csv" => Ok("rml:CSV"),
        "jsonpath" => Ok("rml:JSONPath"),
        "xpath" => Ok("rml:XPath"),
        "sql2008query" => Ok("rml:SQL2008Query"),
        "sql2008table" => Ok("rml:SQL2008Table"),
        "css3" => Ok("rml:CSS3"),
        "sparqlcsv" => Ok("rml:SPARQLCSV"),
        _ => error(format!("unknown reference formulation {name:?}")),
    }
}

impl Compiler {
    pub fn schedule_wot(&mut self, root: &Value) -> Result<()> {
        fn count(source: &Value) -> usize {
            if source.optional_string("type").ok().flatten() == Some("wot") {
                source
                    .get("access")
                    .map_or(0, |access| access.items().len())
            } else {
                0
            }
        }

        let mut next = 0;
        for (key, definitions) in root.mapping()? {
            if !matches!(key.as_str(), "sources" | "mappings") || *definitions == Value::Null {
                continue;
            }
            let inline = key == "mappings";
            for (name, value) in definitions.mapping()? {
                let count = if inline {
                    value
                        .get("sources")
                        .or_else(|| value.get("source"))
                        .map_or(0, |sources| sources.items().iter().map(count).sum())
                } else {
                    count(value.get("viewOn").unwrap_or(value))
                };
                if count != 0 {
                    self.wot_starts.insert((inline, name.clone()), next);
                    next += count;
                }
            }
        }
        Ok(())
    }

    pub fn begin_sources(&mut self, inline: bool, name: &str) {
        self.wot_count = self
            .wot_starts
            .get(&(inline, name.into()))
            .copied()
            .unwrap_or_default();
    }

    pub fn define_access(
        &mut self,
        sources: &[(String, Value)],
        targets: &[(String, Value)],
    ) -> Result<()> {
        for (name, value) in sources {
            if value.get("viewOn").is_some() {
                let id = self.name(name)?;
                self.sources.insert(name.clone(), vec![id]);
                continue;
            }
            self.begin_sources(false, name);
            let descriptions = self
                .source(value)
                .map_err(|e| format!("source {name:?}: {e}"))?;
            let mut ids = Vec::new();
            for (index, description) in descriptions.iter().enumerate() {
                let id = self.name(&numbered(name, descriptions.len(), index))?;
                self.emit(&id, description);
                ids.push(id);
            }
            self.sources.insert(name.clone(), ids);
        }
        for (name, value) in targets {
            let id = self.name(name)?;
            let target = self
                .target(value)
                .map_err(|e| format!("target {name:?}: {e}"))?;
            self.emit(&id, &target);
            self.targets.insert(name.clone(), id);
        }
        Ok(())
    }

    pub fn mapping_sources(&mut self, value: &Value) -> Result<Vec<String>> {
        let items = match value {
            Value::Sequence(items) if items.is_empty() => {
                return error("sources sequence is empty");
            }
            Value::Sequence(items)
                if items.iter().all(|v| matches!(v, Value::String(_)))
                    && !items.iter().all(|v| {
                        v.string()
                            .is_ok_and(|s| self.sources.contains_key(s) || suffix(s).1.is_some())
                    }) =>
            {
                return self
                    .source(value)
                    .map(|sources| sources.iter().map(blank).collect());
            }
            _ => value.items(),
        };
        let mut sources = Vec::new();
        for item in items {
            sources.extend(self.source_reference(item)?);
        }
        Ok(sources)
    }

    pub fn source_reference(&mut self, value: &Value) -> Result<Vec<String>> {
        if let Value::String(name) = value {
            if let Some(source) = self.sources.get(name) {
                return Ok(source.clone());
            }
            if suffix(name).1.is_none() {
                return error(format!("undefined source {name:?}"));
            }
        }
        self.source(value)
            .map(|sources| sources.iter().map(blank).collect())
    }

    pub fn view_source(&mut self, value: &Value) -> Result<Vec<String>> {
        if let Value::String(name) = value
            && !self.sources.contains_key(name)
            && suffix(name).1.is_none()
            && [".csv", ".json", ".xml"]
                .iter()
                .any(|extension| name.ends_with(extension))
        {
            return self
                .source(value)
                .map(|sources| sources.iter().map(blank).collect());
        }
        self.source_reference(value)
    }

    fn source(&mut self, value: &Value) -> Result<Vec<Properties>> {
        let description = match value {
            Value::Mapping(_) => self.keys(value, SOURCE_KEYS)?,
            _ => {
                let entries = value.items();
                if !(1..=2).contains(&entries.len()) {
                    return error("source shortcut needs access and at most one iterator");
                }
                let (access, form) = suffix(entries[0].string()?);
                let access = self.static_access(access)?;
                let mut fields = vec![("access", string(&access))];
                if let Some(form) = form {
                    fields.push(("referenceFormulation", string(form)));
                }
                if let Some(iterator) = entries.get(1) {
                    fields.push(("iterator", string(iterator.string()?)));
                }
                map(&fields)
            }
        };

        let paths = description.required("access")?.items();
        if paths.is_empty() {
            return error("source access sequence is empty");
        }
        let explicit_form = description.optional_string("referenceFormulation")?;
        let explicit_type = description.optional_string("type")?;
        let iterator = description.optional_string("iterator")?;
        let delimiter = description.optional_string("delimiter")?;
        let namespaces = description.get("namespaces");
        let mut shared_form = None;
        let mut result = Vec::new();
        for path in paths {
            let path = path.string()?;
            if path.is_empty() {
                return error("source access is empty");
            }
            let source_type = explicit_type.unwrap_or(
                if path.starts_with("http://") || path.starts_with("https://") {
                    "remotefile"
                } else {
                    "localfile"
                },
            );
            if source_type == "localfile" && explicit_type.is_none() && path.starts_with("jdbc:") {
                return error("database source requires a type");
            }
            let database = !matches!(source_type, "localfile" | "remotefile" | "sparql" | "wot");
            let form = explicit_form
                .or_else(|| {
                    if database {
                        Some("sql2008query")
                    } else if source_type == "sparql" {
                        Some("sparqlcsv")
                    } else if path.ends_with(".csv") {
                        Some("csv")
                    } else if path.ends_with(".json") {
                        Some("jsonpath")
                    } else if path.ends_with(".xml") {
                        Some("xpath")
                    } else {
                        None
                    }
                })
                .ok_or_else(|| format!("source {path:?} requires referenceFormulation"))?;
            if shared_form
                .replace(form)
                .is_some_and(|earlier| earlier != form)
            {
                return error("source access values have different reference formulations");
            }
            let mut form_node = formulation(form)?.to_owned();
            if form != "csv" && iterator.is_none_or(str::is_empty) {
                return error(format!("source {path:?} requires an iterator for {form}"));
            }
            if delimiter.is_some() && form != "csv" {
                return error("delimiter requires the CSV reference formulation");
            }
            if let Some(namespaces) = namespaces {
                if form != "xpath" {
                    return error("namespaces require the XPath reference formulation");
                }
                let mut properties = vec![("a", "rml:XPathReferenceFormulation".into())];
                for (prefix, namespace) in namespaces.mapping()? {
                    properties.push((
                        "rml:namespace",
                        blank(&vec![
                            ("a", "rml:Namespace".into()),
                            ("rml:namespacePrefix", literal(prefix)),
                            ("rml:namespaceURL", literal(namespace.string()?)),
                        ]),
                    ));
                }
                form_node = blank(&properties);
            }

            let mut access = match source_type {
                "localfile" if delimiter.is_some_and(|value| value != ",") => vec![
                    ("a", "csvw:Table".into()),
                    ("csvw:url", literal(path)),
                    (
                        "csvw:dialect",
                        blank(&vec![
                            ("a", "csvw:Dialect".into()),
                            ("csvw:delimiter", literal(delimiter.unwrap())),
                        ]),
                    ),
                ],
                "localfile" => file(path, &description)?,
                "remotefile" => vec![
                    ("a", "dcat:Distribution".into()),
                    ("dcat:downloadURL", iri(absolute(path)?)?),
                ],
                "sparql" => service(path, "sd:SPARQL11Query")?,
                "wot" => Vec::new(),
                _ => self.database(path, source_type, &description)?,
            };
            let mut metadata = access_metadata(&description)?;
            if let Some(nulls) = description.get("nullValues") {
                for null in nulls.items() {
                    if *null == Value::Null {
                        self.warn("YAML null in nullValues ignored; quote it for a string");
                    } else {
                        metadata.push(("rml:null", literal(null.string()?)));
                    }
                }
            }

            let access_node = if source_type == "wot" {
                self.wot(path, &description, metadata)?
            } else {
                access.extend(metadata);
                blank(&access)
            };
            let mut logical = vec![
                ("rml:source", access_node),
                ("rml:referenceFormulation", form_node),
            ];
            if namespaces.is_some() {
                logical.push(("a", "rml:LogicalSource".into()));
            }
            if let Some(iterator) = iterator {
                logical.push(("rml:iterator", literal(iterator)));
            }
            result.push(logical);
        }
        Ok(result)
    }

    fn database(&mut self, path: &str, kind: &str, description: &Value) -> Result<Properties> {
        let mut properties = vec![
            ("a", "d2rq:Database".into()),
            ("d2rq:jdbcDSN", literal(path)),
        ];
        let driver = match kind {
            "mysql" => "com.mysql.cj.jdbc.Driver",
            "postgresql" => "org.postgresql.Driver",
            "mssql" => "com.microsoft.sqlserver.jdbc.SQLServerDriver",
            "oracle" => "oracle.jdbc.driver.OracleDriver",
            "db2" => "com.ibm.db2.jcc.DB2Driver",
            _ => {
                self.warn(format!(
                    "unknown database type {kind:?}; JDBC driver omitted"
                ));
                ""
            }
        };
        if !driver.is_empty() {
            properties.push(("d2rq:jdbcDriver", literal(driver)));
        }
        if let Some(credentials) = description.get("credentials") {
            let credentials = self.keys(credentials, "username password")?;
            for (key, predicate) in [("username", "d2rq:username"), ("password", "d2rq:password")] {
                if let Some(value) = credentials.optional_string(key)? {
                    properties.push((predicate, literal(value)));
                }
            }
        }
        Ok(properties)
    }

    fn wot(&mut self, path: &str, description: &Value, mut metadata: Properties) -> Result<String> {
        absolute(path)?;
        let index = self.wot_count;
        self.wot_count += 1;
        let thing = self.name(&format!("wot_{index}"))?;
        let affordance = self.name(&format!("propertyAffordance_{index}"))?;
        let mut thing_properties = vec![
            ("a", "td:Thing".into()),
            ("td:hasPropertyAffordance", affordance.clone()),
        ];
        let default_security = string("none");
        for security in description
            .get("security")
            .unwrap_or(&default_security)
            .items()
        {
            let security = match security {
                Value::String(kind) if kind == "none" => map(&[("type", string("none"))]),
                _ => self.keys(security, "type in name value")?,
            };
            let kind = match security.required("type")?.string()? {
                "none" => "wotsec:NoSecurityScheme",
                "apikey" => "wotsec:APISecurityScheme",
                kind => return error(format!("unknown WoT security type {kind:?}")),
            };
            let mut security_properties = vec![("a", kind.into())];
            for (key, predicate) in [
                ("in", "wotsec:in"),
                ("name", "wotsec:name"),
                ("value", "rml:value"),
            ] {
                if let Some(value) = security.optional_string(key)? {
                    security_properties.push((predicate, literal(value)));
                }
            }
            thing_properties.push(("td:hasSecurityConfiguration", blank(&security_properties)));
        }
        let operation = match description
            .optional_string("operationType")?
            .unwrap_or("read")
        {
            "read" => "td:readproperty",
            "write" => "td:writeproperty",
            other => return error(format!("unknown WoT operation {other:?}")),
        };
        let mut form = vec![
            ("a", "td:Form".into()),
            ("hctl:hasTarget", literal(path)),
            ("hctl:hasOperationType", operation.into()),
        ];
        if let Some(content_type) = description.optional_string("contentType")? {
            form.push(("hctl:forContentType", literal(content_type)));
        }
        metadata.extend([
            ("a", "td:PropertyAffordance".into()),
            ("td:hasForm", blank(&form)),
        ]);
        self.emit(&thing, &thing_properties);
        self.emit(&affordance, &metadata);
        Ok(affordance)
    }

    pub fn term_targets(&mut self, term: &Value, properties: &mut Properties) -> Result<()> {
        let Some(value) = term.get("targets") else {
            return Ok(());
        };
        let items = match value {
            Value::Sequence(items) if items.is_empty() => {
                return error("targets sequence is empty");
            }
            Value::Sequence(items)
                if items.iter().all(|v| matches!(v, Value::String(_)))
                    && !items.iter().all(|v| {
                        v.string()
                            .is_ok_and(|s| self.targets.contains_key(s) || suffix(s).1.is_some())
                    }) =>
            {
                properties.push(("rml:logicalTarget", blank(&self.target(value)?)));
                return Ok(());
            }
            _ => value.items(),
        };
        for item in items {
            let target = match item {
                Value::String(name) if self.targets.contains_key(name) => {
                    self.targets[name].clone()
                }
                Value::String(name) if suffix(name).1.is_none() => {
                    return error(format!("undefined target {name:?}"));
                }
                _ => blank(&self.target(item)?),
            };
            properties.push(("rml:logicalTarget", target));
        }
        Ok(())
    }

    fn target(&mut self, value: &Value) -> Result<Properties> {
        let description = match value {
            Value::Mapping(_) => self.keys(value, TARGET_KEYS)?,
            _ => {
                let items = value.items();
                if !(1..=3).contains(&items.len()) {
                    return error(
                        "target shortcut needs access and optional serialization and compression",
                    );
                }
                let (path, kind) = suffix(items[0].string()?);
                let path = self.static_access(path)?;
                let mut fields = vec![("access", string(&path))];
                if let Some(kind) = kind {
                    fields.push(("type", string(kind)));
                }
                for (item, key) in items.iter().skip(1).zip(["serialization", "compression"]) {
                    fields.push((key, string(item.string()?)));
                }
                map(&fields)
            }
        };
        let path = description.required("access")?.string()?;
        if path.is_empty() {
            return error("target access is empty");
        }
        let kind = description.optional_string("type")?.unwrap_or("localfile");
        let serialization = description.optional_string("serialization")?;
        let format = if let Some(serialization) = serialization {
            FORMATS
                .iter()
                .find(|(name, _, _)| *name == serialization)
                .ok_or_else(|| format!("unknown target serialization {serialization:?}"))?
                .1
        } else if kind == "localfile" {
            let filename = [
                ".gz", ".zip", ".tar.gz", ".tar.xz", ".targz", ".tarxz", ".tgz", ".txz",
            ]
            .iter()
            .filter_map(|suffix| path.strip_suffix(suffix))
            .min_by_key(|stem| stem.len())
            .unwrap_or(path);
            let extension = filename.rsplit_once('.').map(|(_, extension)| extension);
            FORMATS
                .iter()
                .find(|(_, _, ext)| Some(*ext) == extension && !ext.is_empty())
                .map_or("N-Quads", |entry| entry.1)
        } else {
            "N-Quads"
        };
        let mut access = match kind {
            "localfile" => file(path, &description)?,
            "sparql" | "sd" => service(path, "sd:SPARQL11Update")?,
            _ => return error(format!("unknown target type {kind:?}")),
        };
        access.extend(access_metadata(&description)?);
        if let Some(mode) = description.optional_string("mode")? {
            let resource = match mode {
                "write" => "rml:Write",
                "read" => "rml:Read",
                "append" => "rml:Append",
                "readwrite" => "rml:ReadWrite",
                "writeread" => "rml:WriteRead",
                "appendread" => "rml:AppendRead",
                _ => return error(format!("unknown target mode {mode:?}")),
            };
            if matches!(mode, "append" | "appendread") && format == "JSON-LD" {
                self.warn("appending JSON-LD documents may produce invalid JSON-LD");
            }
            access.push(("rml:mode", resource.into()));
        }
        if format == "N-Quads" && description.optional_string("encoding")? == Some("utf-16") {
            self.warn("N-Quads requires UTF-8 encoding");
        }
        Ok(vec![
            ("rml:serialization", format!("formats:{format}")),
            ("rml:target", blank(&access)),
        ])
    }
}

pub fn numbered(name: &str, count: usize, index: usize) -> String {
    if count > 1 {
        format!("{name}_{index}")
    } else {
        name.into()
    }
}

fn file(path: &str, description: &Value) -> Result<Properties> {
    let root = match description.optional_string("root")?.unwrap_or("mapping") {
        "mapping" => "rml:MappingDirectory",
        "cwd" => "rml:CurrentWorkingDirectory",
        value => return error(format!("unknown file path root {value:?}")),
    };
    Ok(vec![
        ("a", "rml:FilePath".into()),
        ("rml:path", literal(path)),
        ("rml:root", root.into()),
    ])
}

fn access_metadata(description: &Value) -> Result<Properties> {
    let mut result = Vec::new();
    if let Some(encoding) = description.optional_string("encoding")? {
        let resource = match encoding {
            "utf-8" => "rml:UTF-8",
            "utf-16" => "rml:UTF-16",
            _ => return error(format!("unknown encoding {encoding:?}")),
        };
        result.push(("rml:encoding", resource.into()));
    }
    if let Some(compression) = description.optional_string("compression")? {
        if !matches!(compression, "gzip" | "zip" | "targz" | "tarxz") {
            return error(format!("unknown compression {compression:?}"));
        }
        result.push(("rml:compression", format!("rml:{compression}")));
    }
    Ok(result)
}

fn service(path: &str, language: &str) -> Result<Properties> {
    Ok(vec![
        ("a", "sd:Service".into()),
        ("sd:endpoint", iri(absolute(path)?)?),
        ("sd:supportedLanguage", language.into()),
    ])
}
