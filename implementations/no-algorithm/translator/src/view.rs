use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

use crate::{
    Compiler, Properties, Result,
    access::formulation,
    blank, error, list, literal,
    yaml::{Value, map},
};

const ANNOTATIONS: &[(&str, &str)] = &[
    ("iriSafe", "rml:IriSafeAnnotation"),
    ("notNull", "rml:NotNullAnnotation"),
    ("unique", "rml:UniqueAnnotation"),
    ("primaryKey", "rml:PrimaryKeyAnnotation"),
    ("inclusion", "rml:InclusionDependencyAnnotation"),
    ("foreignKey", "rml:ForeignKeyAnnotation"),
];

struct View {
    description: Value,
    fields: Rc<HashSet<String>>,
}

impl Compiler {
    pub fn compile_views(&mut self, sources: &[(String, Value)]) -> Result<()> {
        let mut views = HashMap::new();
        for (name, value) in sources
            .iter()
            .filter(|(_, value)| value.get("viewOn").is_some())
        {
            let description = self.keys(value, "viewOn fields leftJoin innerJoin annotations")?;
            let mut fields = HashSet::new();
            field_paths(description.required("fields")?, "", &mut fields)?;
            for key in ["leftJoin", "innerJoin"] {
                if let Some(joins) = description.get(key) {
                    for join in joins.sequence()? {
                        field_paths(join.required("fields")?, "", &mut fields)?;
                    }
                }
            }
            let fields = Rc::new(fields);
            self.view_fields
                .insert(self.sources[name][0].clone(), fields.clone());
            views.insert(
                name.as_str(),
                View {
                    description,
                    fields,
                },
            );
        }
        check_cycles(&views)?;
        for (name, _) in sources {
            if let Some(view) = views.get(name.as_str()) {
                self.emit_view(name, view, &views)
                    .map_err(|e| format!("view {name:?}: {e}"))?;
            }
        }
        Ok(())
    }

    fn emit_view(&mut self, name: &str, view: &View, views: &HashMap<&str, View>) -> Result<()> {
        self.field_scope = None;
        self.begin_sources(false, name);
        let description = &view.description;
        let sources = self.view_source(description.required("viewOn")?)?;
        let [source] = sources.as_slice() else {
            return error("viewOn must select exactly one source or view");
        };
        let mut properties = vec![("rml:viewOn", source.clone())];
        self.field_scope = self.view_fields.get(source).cloned();
        properties.extend(self.fields(description.required("fields")?, false)?);
        for (key, predicate) in [("leftJoin", "rml:leftJoin"), ("innerJoin", "rml:innerJoin")] {
            if let Some(joins) = description.get(key) {
                for join in joins.sequence()? {
                    let join = self.keys(join, "parent conditions fields")?;
                    let parent = join.required("parent")?.string()?;
                    if !views.contains_key(parent) {
                        return error(format!("undefined parent view {parent:?}"));
                    }
                    let mut props =
                        vec![("rml:parentLogicalView", self.sources[parent][0].clone())];
                    let parent_scope = views[parent].fields.clone();
                    self.field_scope = Some(view.fields.clone());
                    props.extend(self.joins(
                        Some(join.required("conditions")?),
                        false,
                        Some(parent_scope.clone()),
                    )?);
                    self.field_scope = Some(parent_scope);
                    props.extend(self.fields(join.required("fields")?, true)?);
                    properties.push((predicate, blank(&props)));
                }
            }
        }
        if let Some(annotations) = description.get("annotations") {
            let mut primary_key = false;
            for annotation in annotations.sequence()? {
                let annotation = self.keys(annotation, "iriSafe notNull unique primaryKey inclusion foreignKey targetView targetFields")?;
                let kinds: Vec<_> = ANNOTATIONS
                    .iter()
                    .filter(|(key, _)| annotation.get(key).is_some())
                    .collect();
                let [(key, class)] = kinds.as_slice() else {
                    return error("annotation requires exactly one annotation key");
                };
                let names = annotation_names(annotation.required(key)?, view)?;
                if *key == "primaryKey" && std::mem::replace(&mut primary_key, true) {
                    return error("view has more than one primaryKey annotation");
                }
                let mut props = vec![
                    ("a", (*class).into()),
                    ("rml:onFields", string_list(&names)),
                ];
                if matches!(*key, "inclusion" | "foreignKey") {
                    let target = annotation.required("targetView")?.string()?;
                    let target_view = views
                        .get(target)
                        .ok_or_else(|| format!("undefined annotation target view {target:?}"))?;
                    let targets =
                        annotation_names(annotation.required("targetFields")?, target_view)?;
                    if names.len() != targets.len() {
                        return error("annotation and target field counts differ");
                    }
                    if *key == "foreignKey" && !has_unique_fields(target_view, &targets)? {
                        return error(
                            "foreignKey requires a unique or primaryKey annotation on its target fields",
                        );
                    }
                    props.extend([
                        ("rml:targetView", self.sources[target][0].clone()),
                        ("rml:targetFields", string_list(&targets)),
                    ]);
                } else if annotation.get("targetFields").is_some()
                    || annotation.get("targetView").is_some()
                {
                    return error("annotation targets require foreignKey or inclusion");
                }
                properties.push(("rml:structuralAnnotation", blank(&props)));
            }
        }
        self.field_scope = None;
        let id = self.sources[name][0].clone();
        self.emit(&id, &properties);
        Ok(())
    }

    fn fields(&mut self, input: &Value, joined: bool) -> Result<Properties> {
        let fields = input.mapping()?;
        if fields.is_empty() {
            return error("view or field has no fields");
        }
        let mut properties = Vec::new();
        for (name, value) in fields {
            let description = if matches!(value, Value::Mapping(_)) {
                self.keys(
                    value,
                    "value function parameters return iterator referenceFormulation fields",
                )?
            } else {
                map(&[("value", value.clone())])
            };
            let nested = description.get("fields");
            let iterator = description.optional_string("iterator")?;
            let reference_formulation = description.optional_string("referenceFormulation")?;
            let value = description.get("value");
            let function = description.get("function");
            if value.is_some() && function.is_some() {
                return error(format!(
                    "field {name:?} cannot have both value and function"
                ));
            }
            if function.is_none()
                && (description.get("parameters").is_some() || description.get("return").is_some())
            {
                return error(format!(
                    "field {name:?} has parameters or return without a function"
                ));
            }
            let expression = if let Some(value) = value {
                Some(self.expression_properties(value)?)
            } else if function.is_some() {
                let expression = Value::Mapping(
                    description
                        .mapping()?
                        .iter()
                        .filter(|(key, _)| {
                            matches!(key.as_str(), "function" | "parameters" | "return")
                        })
                        .cloned()
                        .collect(),
                );
                Some(self.expression_properties(&expression)?)
            } else {
                None
            };
            if joined && (nested.is_some() || expression.is_none()) {
                return error(format!(
                    "join field {name:?} requires a value and cannot have nested fields"
                ));
            }
            if expression.is_none() && nested.is_none() {
                return error(format!("field {name:?} requires a value or nested fields"));
            }
            let mut field = vec![("rml:fieldName", literal(name))];
            if let Some(expression) = expression {
                if iterator.is_some() || reference_formulation.is_some() {
                    return error(format!(
                        "expression field {name:?} cannot have an iterator or reference formulation"
                    ));
                }
                field.push(("a", "rml:ExpressionField".into()));
                field.extend(expression);
            } else {
                field.push(("a", "rml:IterableField".into()));
                if let Some(iterator) = iterator {
                    field.push(("rml:iterator", literal(iterator)));
                }
                if let Some(form) = reference_formulation {
                    field.push(("rml:referenceFormulation", formulation(form)?.into()));
                }
            }
            if let Some(nested) = nested {
                let outer_scope = self.field_scope.take();
                let nested = self.fields(nested, false);
                self.field_scope = outer_scope;
                field.extend(nested?);
            }
            properties.push(("rml:field", blank(&field)));
        }
        Ok(properties)
    }
}

fn field_paths(value: &Value, parent: &str, fields: &mut HashSet<String>) -> Result<()> {
    for (name, value) in value.mapping()? {
        if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return error(format!("field name {name:?} must be alphanumeric"));
        }
        let path = format!("{parent}{name}");
        if !fields.insert(path.clone()) {
            return error(format!("duplicate field path {path:?}"));
        }
        if let Some(nested) = value.get("fields") {
            field_paths(nested, &format!("{path}."), fields)?;
        }
    }
    Ok(())
}

fn annotation_names<'a>(value: &'a Value, view: &View) -> Result<Vec<&'a str>> {
    let names = value
        .items()
        .iter()
        .map(Value::string)
        .collect::<Result<Vec<_>>>()?;
    if names.is_empty() {
        return error("annotation field list is empty");
    }
    for name in &names {
        if !view.fields.contains(*name) {
            return error(format!("annotation refers to undefined field {name:?}"));
        }
    }
    Ok(names)
}

fn has_unique_fields(view: &View, fields: &[&str]) -> Result<bool> {
    if let Some(annotations) = view.description.get("annotations") {
        for annotation in annotations.sequence()? {
            for key in ["unique", "primaryKey"] {
                if let Some(value) = annotation.get(key) {
                    let names = annotation_names(value, view)?;
                    if names.len() == fields.len() && names.iter().all(|name| fields.contains(name))
                    {
                        return Ok(true);
                    }
                }
            }
        }
    }
    Ok(false)
}

fn string_list(names: &[&str]) -> String {
    list(&names.iter().map(|name| literal(name)).collect::<Vec<_>>())
}

fn check_cycles(views: &HashMap<&str, View>) -> Result<()> {
    let mut processed = HashSet::new();
    for start in views.keys() {
        let mut path = HashSet::new();
        let mut current = *start;
        while let Some(view) = views.get(current) {
            if processed.contains(current) {
                break;
            }
            if !path.insert(current) {
                return error(format!("cyclic viewOn at {current:?}"));
            }
            match view.description.required("viewOn")? {
                Value::String(name) => current = name,
                _ => break,
            }
        }
        processed.extend(path);
    }
    Ok(())
}
