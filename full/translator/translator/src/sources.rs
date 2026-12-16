use crate::{compiler::*, yaml::Value as V};
use std::collections::HashSet;

const CSVW: &str = "http://www.w3.org/ns/csvw#";
const D2RQ: &str = "http://www.wiwiss.fu-berlin.de/suhl/bizer/D2RQ/0.1#";
const SD: &str = "http://www.w3.org/ns/sparql-service-description#";
const TD: &str = "https://www.w3.org/2019/wot/td#";
const HCTL: &str = "https://www.w3.org/2019/wot/hypermedia#";
const SECURITY: &str = "https://www.w3.org/2019/wot/security#";

fn vocabulary(namespace: &str, name: &str) -> NamedNode {
    iri(&format!("{namespace}{name}"))
}
fn nonempty(s: &str, field: &str) -> Result<()> {
    if s.is_empty() {
        Err(format!("{field} cannot be empty"))
    } else {
        Ok(())
    }
}
fn formulation(s: &str) -> Result<NamedNode> {
    Ok(rml(match s {
        "csv" => "CSV",
        "jsonpath" => "JSONPath",
        "xpath" => "XPath",
        "sql2008query" => "SQL2008Query",
        "sql2008table" => "SQL2008Table",
        "css3" => "CSS3",
        "sparqlcsv" => "SPARQLCSV",
        _ => return Err(format!("unknown reference formulation {s:?}")),
    }))
}
fn source_type(access: &str) -> &str {
    if access.starts_with("http://") || access.starts_with("https://") {
        "remotefile"
    } else {
        "localfile"
    }
}
fn source_formulation<'a>(map: &'a [(String, V)], access: &str) -> Result<&'a str> {
    if let Some(value) = string(map, "referenceFormulation")? {
        return Ok(value);
    }
    match string(map, "type")?.unwrap_or_else(|| source_type(access)) {
        "localfile" | "remotefile" => match access.rsplit('.').next() {
            Some("csv") => Ok("csv"),
            Some("json") => Ok("jsonpath"),
            Some("xml") => Ok("xpath"),
            _ => Err(format!("no reference formulation for source {access:?}")),
        },
        "sparql" => Ok("sparqlcsv"),
        "wot" => Err("Web of Things source needs a reference formulation".into()),
        _ => Ok("sql2008query"),
    }
}
fn compression(value: &str) -> Result<NamedNode> {
    match value {
        "gzip" | "zip" | "targz" | "tarxz" => Ok(rml(value)),
        _ => Err(format!("unknown compression {value:?}")),
    }
}
fn encoding(value: &str) -> Result<NamedNode> {
    match value {
        "utf-8" => Ok(rml("UTF-8")),
        "utf-16" => Ok(rml("UTF-16")),
        _ => Err(format!("unknown encoding {value:?}")),
    }
}
fn root(value: Option<&str>) -> Result<NamedNode> {
    match value {
        None | Some("mapping") => Ok(rml("MappingDirectory")),
        Some("cwd") => Ok(rml("CurrentWorkingDirectory")),
        Some(value) => Err(format!("unknown file root {value:?}")),
    }
}
fn source_maps(value: &V) -> Result<Vec<V>> {
    let map = match value {
        V::Map(map) => map.clone(),
        v => {
            let args = v.items();
            if args.is_empty() || args.len() > 2 {
                return Err("source shortcut needs an access and optional iterator".into());
            }
            let (access, suffix) = split_suffix(args[0].string()?);
            let mut map = vec![("access".to_owned(), V::String(access.to_owned()))];
            if let Some(suffix) = suffix {
                formulation(suffix)?;
                map.push((
                    "referenceFormulation".to_owned(),
                    V::String(suffix.to_owned()),
                ));
            }
            if let Some(iterator) = args.get(1) {
                map.push(("iterator".to_owned(), iterator.clone()));
            }
            map
        }
    };
    let access = required(get(&map, "access"), "source access")?.items();
    if access.is_empty() {
        return Err("source access sequence cannot be empty".into());
    }
    let first = source_formulation(&map, access[0].string()?)?;
    let mut expanded = Vec::new();
    for access in access {
        let path = access.string()?;
        nonempty(path, "source access")?;
        if source_formulation(&map, path)? != first {
            return Err("source access values require different reference formulations".into());
        }
        let mut map = map.clone();
        let entry = map.iter_mut().find(|(k, _)| k == "access").unwrap();
        entry.1 = access.clone();
        expanded.push(V::Map(map));
    }
    Ok(expanded)
}

impl Compiler {
    pub fn define_sources(&mut self, value: Option<&V>) -> Result<()> {
        let Some(value) = value.filter(|v| **v != V::Null) else {
            return Ok(());
        };
        let definitions = value.map()?;
        for (name, value) in definitions {
            let count = if is_view(value) {
                1
            } else {
                source_maps(value)?.len()
            };
            let ids = (0..count)
                .map(|i| {
                    self.rule(&if count == 1
                        && !value
                            .map()
                            .is_ok_and(|map| matches!(get(map, "access"), Some(V::Seq(_))))
                    {
                        name.clone()
                    } else {
                        format!("{name}_{i}")
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            self.named_sources.insert(name.clone(), ids);
            self.source_definitions.insert(name.clone(), value.clone());
        }
        for (name, value) in definitions {
            let ids = self.named_sources[name].clone();
            if is_view(value) {
                self.check_view_chain(name, &mut HashSet::new())?;
                self.emit_view(&ids[0], value)?;
            } else {
                for (id, map) in ids.iter().zip(source_maps(value)?) {
                    self.emit_source(id, map.map()?, None)?;
                }
            }
        }
        Ok(())
    }
    fn check_view_chain(&self, name: &str, chain: &mut HashSet<String>) -> Result<()> {
        if !chain.insert(name.to_owned()) {
            return Err(format!("cyclic viewOn reference involving {name:?}"));
        }
        let current = &self.source_definitions[name];
        if let Some(V::String(source)) = get(current.map().unwrap_or(&[]), "viewOn") {
            if self.source_definitions.get(source).is_some_and(is_view) {
                self.check_view_chain(source, chain)?;
            }
        }
        chain.remove(name);
        Ok(())
    }
    pub fn resolve_sources(&mut self, value: &V) -> Result<Vec<SourceRef>> {
        let values = if let V::Seq(v) = value {
            if v.is_empty() {
                return Err("sources sequence cannot be empty".into());
            }
            if v.iter().all(|i| matches!(i, V::String(_)))
                && !v.iter().all(|i| {
                    i.string()
                        .is_ok_and(|s| self.named_sources.contains_key(s) || s.contains('~'))
                })
            {
                std::slice::from_ref(value)
            } else {
                v
            }
        } else {
            std::slice::from_ref(value)
        };
        let mut sources = Vec::new();
        for v in values {
            if let V::String(s) = v {
                if let Some(ids) = self.named_sources.get(s) {
                    sources.extend(ids.iter().cloned().map(SourceRef::Named));
                    continue;
                }
                if !s.contains('~') {
                    return Err(format!("undefined source {s:?}"));
                }
            }
            for value in source_maps(v)? {
                let map = value.map()?;
                let wot = if string(map, "type")? == Some("wot") {
                    let access = required(get(map, "access"), "source access")?.string()?;
                    Some(self.wot(access, map)?)
                } else {
                    None
                };
                sources.push(SourceRef::Inline { value, wot });
            }
        }
        Ok(sources)
    }
    pub fn emit_source_ref(&mut self, reference: &SourceRef) -> Result<Resource> {
        match reference {
            SourceRef::Named(node) => Ok(node.clone()),
            SourceRef::Inline { value, wot } => {
                let node = self.blank();
                self.emit_source(&node, value.map()?, wot.as_ref())?;
                Ok(node)
            }
        }
    }
    fn file(&mut self, node: &Resource, path: &str, root_value: Option<&str>) -> Result<()> {
        self.class(node, rml("FilePath"));
        self.add(node, "path", lit(path));
        self.add(node, "root", root(root_value)?);
        Ok(())
    }
    fn emit_source(
        &mut self,
        logical: &Resource,
        map: &[(String, V)],
        wot: Option<&Resource>,
    ) -> Result<()> {
        self.keys(map,"access|type|referenceFormulation|namespaces|iterator|delimiter|encoding|compression|nullValues nullValue|root|credentials|contentType|operationType|security","source");
        let access = required(get(map, "access"), "source access")?.string()?;
        let source_type = string(map, "type")?.unwrap_or_else(|| source_type(access));
        let form = source_formulation(map, access)?;
        let mut reference = Resource::from(formulation(form)?);
        if let Some(namespaces) = get(map, "namespaces") {
            if form != "xpath" {
                return Err("XML namespaces require the xpath reference formulation".into());
            }
            self.class(logical, rml("LogicalSource"));
            reference = self.blank();
            self.class(&reference, rml("XPathReferenceFormulation"));
            for (p, ns) in namespaces.map()? {
                let node = self.blank();
                self.class(&node, rml("Namespace"));
                self.add(&node, "namespacePrefix", lit(p));
                self.add(&node, "namespaceURL", lit(ns.string()?));
                self.add(&reference, "namespace", node);
            }
        }
        self.add(logical, "referenceFormulation", reference);
        let iterator = string(map, "iterator")?;
        if let Some(iterator) = iterator {
            nonempty(iterator, "iterator")?;
            self.add(logical, "iterator", lit(iterator));
        } else if form != "csv" {
            return Err(format!("source {access:?} needs an iterator for {form}"));
        }
        let mut source = self.blank();
        let delimiter = string(map, "delimiter")?;
        let root_setting = string(map, "root")?;
        if root_setting.is_some() {
            root(root_setting)?;
        }
        if delimiter.is_some_and(|s| s.chars().count() != 1) {
            return Err("CSV delimiter must be one character".into());
        }
        match source_type {
            "wot" => {
                source = match wot {
                    Some(node) => node.to_owned(),
                    None => self.wot(access, map)?,
                }
            }
            "sparql" => self.endpoint(&source, access, "SPARQL11Query")?,
            "localfile" | "remotefile" if form == "csv" && delimiter.is_some_and(|s| s != ",") => {
                let dialect = self.blank();
                self.class(&dialect, vocabulary(CSVW, "Dialect"));
                self.triple(
                    &dialect,
                    &vocabulary(CSVW, "delimiter"),
                    lit(delimiter.unwrap()),
                );
                self.class(&source, vocabulary(CSVW, "Table"));
                self.triple(&source, &vocabulary(CSVW, "url"), lit(access));
                self.triple(&source, &vocabulary(CSVW, "dialect"), dialect);
            }
            "localfile" => self.file(&source, access, root_setting)?,
            "remotefile" => {
                if !absolute(access) {
                    return Err("remote file access must be an absolute IRI".into());
                }
                source = iri(access).into();
            }
            driver_type => {
                self.class(&source, vocabulary(D2RQ, "Database"));
                self.triple(&source, &vocabulary(D2RQ, "jdbcDSN"), lit(access));
                let driver = match driver_type {
                    "mysql" => Some("com.mysql.cj.jdbc.Driver"),
                    "postgresql" => Some("org.postgresql.Driver"),
                    "mssql" => Some("com.microsoft.sqlserver.jdbc.SQLServerDriver"),
                    "oracle" => Some("oracle.jdbc.driver.OracleDriver"),
                    "db2" => Some("com.ibm.db2.jcc.DB2Driver"),
                    _ => None,
                };
                if let Some(driver) = driver {
                    self.triple(&source, &vocabulary(D2RQ, "jdbcDriver"), lit(driver));
                } else {
                    self.warnings.push(format!(
                        "unknown database type {driver_type:?}; no JDBC driver generated"
                    ));
                }
                if let Some(credentials) = get(map, "credentials") {
                    let credentials = credentials.map()?;
                    self.keys(credentials, "username|password", "database credentials");
                    for key in ["username", "password"] {
                        if let Some(v) = string(credentials, key)? {
                            self.triple(&source, &vocabulary(D2RQ, key), lit(v));
                        }
                    }
                }
            }
        }
        self.add(logical, "source", source.clone());
        if let Some(v) = string(map, "compression")? {
            self.add(&source, "compression", compression(v)?);
        }
        if let Some(v) = string(map, "encoding")? {
            self.add(&source, "encoding", encoding(v)?);
        }
        if let Some(nulls) = get(map, "nullValues nullValue") {
            for null in nulls.items() {
                let value = match null {
                    V::Null => {
                        self.warnings
                            .push("YAML null in nullValues; quote the text to match it".into());
                        continue;
                    }
                    V::String(value) => lit(value),
                    V::Scalar(value, kind) => {
                        Literal::new_typed_literal(value.as_str(), vocabulary(XSD, kind))
                    }
                    _ => return Err("nullValues must contain scalar values".into()),
                };
                self.add(&source, "null", value);
            }
        }
        Ok(())
    }
    fn endpoint(&mut self, node: &Resource, access: &str, language: &str) -> Result<()> {
        if !absolute(access) {
            return Err("SPARQL endpoint must be an absolute IRI".into());
        }
        self.class(node, vocabulary(SD, "Service"));
        self.triple(
            node,
            &vocabulary(SD, "supportedLanguage"),
            vocabulary(SD, language),
        );
        self.triple(node, &vocabulary(SD, "endpoint"), iri(access));
        Ok(())
    }
    fn wot(&mut self, access: &str, map: &[(String, V)]) -> Result<Resource> {
        let index = self.wot_count;
        self.wot_count += 1;
        let thing = self.rule(&format!("wot_{index}"))?;
        let property = self.rule(&format!("propertyAffordance_{index}"))?;
        let form = self.blank();
        self.class(&thing, vocabulary(TD, "Thing"));
        self.triple(
            &thing,
            &vocabulary(TD, "hasPropertyAffordance"),
            property.clone(),
        );
        self.class(&property, vocabulary(TD, "PropertyAffordance"));
        self.triple(&property, &vocabulary(TD, "hasForm"), form.clone());
        self.class(&form, vocabulary(TD, "Form"));
        self.triple(&form, &vocabulary(HCTL, "hasTarget"), lit(access));
        if let Some(content) = string(map, "contentType")? {
            self.triple(&form, &vocabulary(HCTL, "forContentType"), lit(content));
        }
        let operation = match string(map, "operationType")?.unwrap_or("read") {
            "read" => "readproperty",
            "write" => "writeproperty",
            _ => return Err("invalid WoT operationType".into()),
        };
        self.triple(
            &form,
            &vocabulary(HCTL, "hasOperationType"),
            vocabulary(TD, operation),
        );
        let default = V::String("none".into());
        for security in get(map, "security").unwrap_or(&default).items() {
            let node = self.blank();
            self.triple(
                &thing,
                &vocabulary(TD, "hasSecurityConfiguration"),
                node.clone(),
            );
            let map = match security {
                V::String(s) if s == "none" => &[][..],
                V::Map(map) => map,
                _ => return Err("invalid WoT security description".into()),
            };
            self.keys(map, "type|in|name|value v", "WoT security");
            match string(map, "type")?.unwrap_or("none") {
                "none" => self.class(&node, vocabulary(SECURITY, "NoSecurityScheme")),
                "apikey" => {
                    self.class(&node, vocabulary(SECURITY, "APISecurityScheme"));
                    for (key, property) in [("in", "in"), ("name", "name"), ("value v", "value")] {
                        if let Some(value) = string(map, key)? {
                            self.triple(&node, &vocabulary(SECURITY, property), lit(value));
                        }
                    }
                }
                _ => return Err("invalid WoT security type".into()),
            }
        }
        Ok(property)
    }

    fn emit_view(&mut self, node: &Resource, value: &V) -> Result<()> {
        let map = value.map()?;
        self.keys(map, "viewOn|fields|leftJoin|innerJoin|annotations", "view");
        let on = self.resolve_sources(required(get(map, "viewOn"), "viewOn")?)?;
        if on.len() != 1 {
            return Err("viewOn must designate exactly one source".into());
        }
        let source = self.emit_source_ref(&on[0])?;
        self.add(node, "viewOn", source);
        self.fields(node, required(get(map, "fields"), "view fields")?, false)?;
        for property in ["leftJoin", "innerJoin"] {
            if let Some(joins) = get(map, property) {
                for join in joins.seq()? {
                    let join = join.map()?;
                    self.keys(join, "parent|conditions condition c|fields", "view join");
                    let parent = required(get(join, "parent"), "join parent")?.string()?;
                    let target = self.view_id(parent)?;
                    let conditions = self.joins(Some(required(
                        get(join, "conditions condition c"),
                        "join conditions",
                    )?))?;
                    let field = self.blank();
                    self.add(node, property, field.clone());
                    self.add(&field, "parentLogicalView", target);
                    self.emit_joins(&field, &conditions);
                    self.fields(&field, required(get(join, "fields"), "join fields")?, true)?;
                }
            }
        }
        if let Some(annotations) = get(map, "annotations") {
            self.view_annotations(node, map, annotations)?;
        }
        Ok(())
    }
    fn view_id(&self, name: &str) -> Result<Resource> {
        if !self.source_definitions.get(name).is_some_and(is_view) {
            return Err(format!("undefined view {name:?}"));
        }
        Ok(self.named_sources[name][0].clone())
    }
    fn fields(&mut self, node: &Resource, fields: &V, join: bool) -> Result<()> {
        let fields = fields.map()?;
        if fields.is_empty() {
            return Err("fields mapping cannot be empty".into());
        }
        for (name, value) in fields {
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err(format!("field name {name:?} must be alphanumeric"));
            }
            let field = self.blank();
            self.add(node, "field", field.clone());
            self.add(&field, "fieldName", lit(name));
            let (value, map) = match value {
                V::Map(map) => (get(map, "value v"), &map[..]),
                _ => (Some(value), &[][..]),
            };
            self.keys(
                map,
                "value v|function fn f|parameters pms|return|iterator|referenceFormulation|fields",
                "view field",
            );
            let nested = get(map, "fields");
            let function = get(map, "function fn f").is_some();
            if value.is_some() && function {
                return Err("field cannot have both value and function".into());
            }
            if join && (nested.is_some() || (value.is_none() && !function)) {
                return Err("a join field needs a value and cannot have nested fields".into());
            }
            if value.is_some() || function {
                self.class(&field, rml("ExpressionField"));
                if let Some(value) = value {
                    self.field_value(&field, value)?;
                } else {
                    self.field_function(&field, map)?;
                }
            } else {
                if nested.is_none() {
                    return Err("field needs a value or nested fields".into());
                }
                self.class(&field, rml("IterableField"));
                if let Some(iter) = string(map, "iterator")? {
                    self.add(&field, "iterator", lit(iter));
                }
                if let Some(form) = string(map, "referenceFormulation")? {
                    self.add(&field, "referenceFormulation", formulation(form)?);
                }
            }
            if let Some(nested) = nested {
                self.fields(&field, nested, false)?;
            }
        }
        Ok(())
    }
    fn view_annotations(
        &mut self,
        node: &Resource,
        view: &[(String, V)],
        annotations: &V,
    ) -> Result<()> {
        let kinds = [
            ("iriSafe", "IriSafeAnnotation"),
            ("notNull", "NotNullAnnotation"),
            ("unique", "UniqueAnnotation"),
            ("primaryKey", "PrimaryKeyAnnotation"),
            ("inclusion", "InclusionAnnotation"),
            ("foreignKey", "ForeignKeyAnnotation"),
        ];
        let mut primary = false;
        for annotation in annotations.seq()? {
            let map = annotation.map()?;
            self.keys(
                map,
                "iriSafe|notNull|unique|primaryKey|inclusion|foreignKey|targetView|targetFields",
                "view annotation",
            );
            let specified: Vec<_> = kinds
                .iter()
                .filter_map(|(key, class)| get(map, key).map(|v| (*key, *class, v)))
                .collect();
            let [(key, class, fields)] = specified.as_slice() else {
                return Err("annotation must specify exactly one annotation kind".into());
            };
            if *key == "primaryKey" && std::mem::replace(&mut primary, true) {
                return Err("view has more than one primary key annotation".into());
            }
            let fields = field_names(fields)?;
            validate_fields(view, &fields)?;
            let annotation = self.blank();
            self.add(node, "structuralAnnotation", annotation.clone());
            self.class(&annotation, rml(class));
            let list = self.list(fields.iter().map(|s| lit(s)).collect());
            self.add(&annotation, "onFields", list);
            if matches!(*key, "foreignKey" | "inclusion") {
                let name = required(get(map, "targetView"), "annotation targetView")?.string()?;
                let id = self.view_id(name)?;
                let target = self.source_definitions[name].map()?;
                let targets = field_names(required(
                    get(map, "targetFields"),
                    "annotation targetFields",
                )?)?;
                if fields.len() != targets.len() {
                    return Err("annotation has a different number of target fields".into());
                }
                validate_fields(target, &targets)?;
                if *key == "foreignKey" {
                    let unique = get(target, "annotations")
                        .map(V::seq)
                        .transpose()?
                        .unwrap_or(&[]);
                    let mut expected = targets.clone();
                    expected.sort_unstable();
                    if !unique.iter().any(|a| {
                        a.map()
                            .ok()
                            .and_then(|a| get(a, "unique primaryKey"))
                            .and_then(|v| field_names(v).ok())
                            .is_some_and(|mut f| {
                                f.sort_unstable();
                                f == expected
                            })
                    }) {
                        return Err(
                            "foreign key target fields lack a unique or primary key annotation"
                                .into(),
                        );
                    }
                }
                self.add(&annotation, "targetView", id);
                let terms = self.list(targets.iter().map(|s| lit(s)).collect());
                self.add(&annotation, "targetFields", terms);
            } else if get(map, "targetView targetFields").is_some() {
                return Err("annotation target requires inclusion or foreignKey".into());
            }
        }
        Ok(())
    }

    pub fn define_targets(&mut self, value: Option<&V>) -> Result<()> {
        let Some(value) = value.filter(|v| **v != V::Null) else {
            return Ok(());
        };
        for (name, value) in value.map()? {
            let node = self.rule(name)?;
            self.emit_target(&node, value)?;
            self.named_targets.insert(name.clone(), node);
        }
        Ok(())
    }
    pub fn target_items(&self, value: &V) -> Result<Vec<V>> {
        if let V::Seq(values) = value {
            if values.is_empty() {
                return Err("targets sequence cannot be empty".into());
            }
            if values.iter().all(|v| matches!(v, V::String(_)))
                && !values.iter().all(|v| {
                    v.string()
                        .is_ok_and(|s| self.named_targets.contains_key(s) || s.contains('~'))
                })
            {
                return Ok(vec![value.clone()]);
            }
        }
        Ok(value.items().to_vec())
    }
    pub fn emit_target_refs(&mut self, parent: &Resource, targets: &[V]) -> Result<()> {
        for target in targets {
            let node = if let V::String(s) = target {
                match self.named_targets.get(s) {
                    Some(node) => node.clone(),
                    None if s.contains('~') => {
                        let node = self.blank();
                        self.emit_target(&node, target)?;
                        node
                    }
                    None => return Err(format!("undefined target {s:?}")),
                }
            } else {
                let node = self.blank();
                self.emit_target(&node, target)?;
                node
            };
            self.add(parent, "logicalTarget", node);
        }
        Ok(())
    }
    fn emit_target(&mut self, logical: &Resource, target: &V) -> Result<()> {
        let temporary;
        let map = match target {
            V::Map(m) => m,
            value => {
                let args = value.items();
                if args.is_empty() || args.len() > 3 {
                    return Err("target shortcut needs one to three items".into());
                }
                let (access, kind) = split_suffix(args[0].string()?);
                temporary = [
                    ("access", Some(V::String(access.to_owned()))),
                    ("type", kind.map(|s| V::String(s.to_owned()))),
                    ("serialization", args.get(1).cloned()),
                    ("compression", args.get(2).cloned()),
                ]
                .into_iter()
                .filter_map(|(k, v)| v.map(|v| (k.to_owned(), v)))
                .collect();
                &temporary
            }
        };
        self.keys(
            map,
            "access|type|serialization|compression|encoding|mode|root",
            "target",
        );
        let access = required(get(map, "access"), "target access")?.string()?;
        nonempty(access, "target access")?;
        let kind = string(map, "type")?.unwrap_or("localfile");
        let target = self.blank();
        match kind {
            "localfile" => self.file(&target, access, string(map, "root")?)?,
            "sd" | "sparql" => self.endpoint(&target, access, "SPARQL11Update")?,
            _ => return Err(format!("unknown target type {kind:?}")),
        }
        let serialization = string(map, "serialization")?
            .or_else(|| {
                if kind == "localfile" {
                    extension_format(access)
                } else {
                    None
                }
            })
            .unwrap_or("nquads");
        let &(.., resource) = FORMATS
            .iter()
            .find(|(name, _, _)| *name == serialization)
            .ok_or_else(|| format!("unknown target serialization {serialization:?}"))?;
        self.add(
            logical,
            "serialization",
            vocabulary("http://www.w3.org/ns/formats/", resource),
        );
        self.add(logical, "target", target.clone());
        if let Some(value) = string(map, "compression")? {
            self.add(&target, "compression", compression(value)?);
        }
        if let Some(value) = string(map, "encoding")? {
            if value != "utf-8" && matches!(serialization, "nquads" | "ntriples") {
                self.warnings
                    .push(format!("{serialization} requires UTF-8"));
            }
            self.add(&target, "encoding", encoding(value)?);
        }
        if let Some(value) = string(map, "mode")? {
            let mode = match value {
                "write" => "Write",
                "read" => "Read",
                "append" => "Append",
                "readwrite" => "ReadWrite",
                "writeread" => "WriteRead",
                "appendread" => "AppendRead",
                _ => return Err(format!("unknown target mode {value:?}")),
            };
            if matches!(value, "append" | "appendread")
                && !matches!(serialization, "nquads" | "ntriples")
            {
                self.warnings
                    .push(format!("appending may produce invalid {serialization}"));
            }
            self.add(&target, "mode", rml(mode));
        }
        Ok(())
    }
}

fn is_view(value: &V) -> bool {
    value.map().is_ok_and(|m| get(m, "viewOn").is_some())
}
fn field_names(v: &V) -> Result<Vec<&str>> {
    if v.items().is_empty() {
        return Err("annotation fields cannot be empty".into());
    }
    v.items().iter().map(V::string).collect()
}
fn validate_fields(map: &[(String, V)], names: &[&str]) -> Result<()> {
    for name in names {
        let base = get(map, "fields").is_some_and(|fields| has_field(fields, name));
        let joined = ["leftJoin", "innerJoin"]
            .iter()
            .filter_map(|key| get(map, key))
            .flat_map(V::items)
            .any(|join| {
                join.map()
                    .ok()
                    .and_then(|m| get(m, "fields"))
                    .is_some_and(|fields| has_field(fields, name))
            });
        if !base && !joined {
            return Err(format!("annotation references undefined field {name:?}"));
        }
    }
    Ok(())
}
fn has_field(map: &V, path: &str) -> bool {
    let Ok(map) = map.map() else {
        return false;
    };
    let (key, rest) = path
        .split_once('.')
        .map_or((path, None), |(key, tail)| (key, Some(tail)));
    let Some((_, value)) = map.iter().find(|(name, _)| name == key) else {
        return false;
    };
    rest.is_none_or(|rest| {
        value
            .map()
            .ok()
            .and_then(|fields| get(fields, "fields"))
            .is_some_and(|fields| has_field(fields, rest))
    })
}

const FORMATS: &[(&str, &str, &str)] = &[
    ("nquads", "nq", "N-Quads"),
    ("jsonld", "jsonld", "JSON-LD"),
    ("n3", "n3", "N3"),
    ("ntriples", "nt", "N-Triples"),
    ("ldpatch", "", "LD_Patch"),
    ("microdata", "", "microdata"),
    ("owlxml", "owx", "OWL_XML"),
    ("owlfunctional", "ofn", "OWL_Functional"),
    ("owlmanchester", "omn", "OWL_Manchester"),
    ("powder", "", "POWDER"),
    ("powder-s", "", "POWDER-S"),
    ("prov-n", "provn", "PROV-N"),
    ("prov-xml", "provx", "PROV-XML"),
    ("rdfa", "", "RDFa"),
    ("rdfjson", "rj", "RDF_JSON"),
    ("rdfxml", "rdf", "RDF_XML"),
    ("rifxml", "", "RIF_XML"),
    ("sparqlxml", "srx", "SPARQL_Results_XML"),
    ("sparqljson", "srj", "SPARQL_Results_JSON"),
    ("sparqlcsv", "", "SPARQL_Results_CSV"),
    ("sparqltsv", "", "SPARQL_Results_TSV"),
    ("turtle", "ttl", "Turtle"),
    ("trig", "trig", "TriG"),
];
fn extension_format(access: &str) -> Option<&'static str> {
    let access = [
        ".tar.gz", ".tar.xz", ".targz", ".tarxz", ".gzip", ".zip", ".gz", ".xz",
    ]
    .iter()
    .find_map(|s| access.strip_suffix(s))
    .unwrap_or(access);
    let extension = access.rsplit_once('.')?.1;
    FORMATS
        .iter()
        .find(|(_, s, _)| !s.is_empty() && *s == extension)
        .map(|(name, _, _)| *name)
}
