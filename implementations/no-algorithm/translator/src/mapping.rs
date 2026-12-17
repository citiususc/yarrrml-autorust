use crate::{
    Compiler, Properties, Result, absolute,
    access::numbered,
    blank, error, iri,
    term::{Position, gather, rdf_type},
    yaml::Value,
};

#[derive(Clone)]
pub struct Rule {
    id: String,
    source: Option<String>,
    subject: Value,
    subject_count: usize,
    base: Option<String>,
}

struct Combination {
    predicates: Vec<Value>,
    inverse: Vec<Value>,
    objects: Vec<Value>,
    graphs: Option<Value>,
    conditions: Option<Value>,
}

impl Compiler {
    pub fn compile_mappings(&mut self, mappings: &[(String, Value)]) -> Result<Vec<String>> {
        let mut descriptions = Vec::new();
        for (name, value) in mappings {
            let mapping = self
                .keys(
                    value,
                    "sources subjects predicateobjects graphs conditions base",
                )
                .map_err(|e| format!("mapping {name:?}: {e}"))?;
            if mapping.mapping()?.is_empty() {
                return error(format!("mapping {name:?} has no content"));
            }
            self.begin_sources(true, name);
            let sources = mapping
                .get("sources")
                .map(|sources| self.mapping_sources(sources))
                .transpose()?
                .map_or_else(
                    || vec![None],
                    |sources| sources.into_iter().map(Some).collect(),
                );
            let subjects = mapping.get("subjects").unwrap_or(&Value::Null).items();
            if subjects.is_empty() {
                return error(format!("mapping {name:?} has an empty subject list"));
            }
            let base = mapping
                .optional_string("base")?
                .map(absolute)
                .transpose()?
                .map(str::to_owned)
                .or_else(|| self.base.clone());
            let mut rules = Vec::new();
            for source in &sources {
                for subject in subjects {
                    let id =
                        self.name(&numbered(name, sources.len() * subjects.len(), rules.len()))?;
                    rules.push(Rule {
                        id,
                        source: source.clone(),
                        subject: subject.clone(),
                        subject_count: subjects.len(),
                        base: base.clone(),
                    });
                }
            }
            self.mappings.insert(name.clone(), rules);
            descriptions.push((name, mapping));
        }

        let mut ids = Vec::new();
        for (name, mapping) in descriptions {
            self.emit_mapping(name, &mapping, &mut ids)
                .map_err(|e| format!("mapping {name:?}: {e}"))?;
        }
        Ok(ids)
    }

    fn emit_mapping(&mut self, name: &str, mapping: &Value, ids: &mut Vec<String>) -> Result<()> {
        let rules = self.mappings[name].clone();
        let combinations = mapping
            .get("predicateobjects")
            .map(Value::sequence)
            .transpose()?
            .unwrap_or(&[])
            .iter()
            .map(|value| self.combination(value))
            .collect::<Result<Vec<_>>>()?;
        let mapping_conditions = mapping.get("conditions");
        let mapping_graphs = mapping.get("graphs");

        for rule in &rules {
            self.term_base.clone_from(&rule.base);
            self.field_scope = rule
                .source
                .as_ref()
                .and_then(|source| self.view_fields.get(source))
                .cloned();
            let start_references = self.references;
            let mut subject = self.term(&rule.subject, Position::Subject)?;
            if let Some(conditions) = mapping_conditions {
                subject.extend(self.conditions(conditions)?);
            }
            subject.extend(self.graphs(mapping_graphs)?);
            let mut properties = rule.head(subject)?;
            for combination in &combinations {
                properties.extend(self.forward_combination(combination)?);
            }
            if rule.source.is_none() && self.references != start_references {
                self.warn(format!("mapping {name:?} uses references without a source"));
            }
            self.emit(&rule.id, &properties);
            ids.push(rule.id.clone());
        }

        let mut inverse_number = 0;
        for combination in combinations
            .iter()
            .filter(|combination| !combination.inverse.is_empty())
        {
            for object in &combination.objects {
                let name = format!("{name}_inverse_{inverse_number}");
                inverse_number += 1;
                self.inverse(
                    &name,
                    &rules,
                    combination,
                    object,
                    mapping_conditions,
                    mapping_graphs,
                    ids,
                )?;
            }
        }
        Ok(())
    }

    fn combination(&mut self, value: &Value) -> Result<Combination> {
        let (predicates, objects, modifier) = match value {
            Value::Sequence(items) if (2..=3).contains(&items.len()) => {
                (items[0].items(), &items[1], items.get(2))
            }
            Value::Sequence(_) => {
                return error(
                    "predicate-object shortcut needs predicates, objects and an optional modifier",
                );
            }
            _ => {
                let description = self.keys(
                    value,
                    "predicates inversepredicates objects graphs conditions",
                )?;
                let predicates = description
                    .get("predicates")
                    .map(Value::items)
                    .unwrap_or(&[])
                    .to_vec();
                let inverse = description
                    .get("inversepredicates")
                    .map(Value::items)
                    .unwrap_or(&[])
                    .to_vec();
                if predicates.is_empty() && inverse.is_empty() {
                    return error(
                        "predicate-object combination requires predicates or inversepredicates",
                    );
                }
                let objects = self.objects(description.required("objects")?, None)?;
                return Ok(Combination {
                    predicates,
                    inverse,
                    objects,
                    graphs: description.get("graphs").cloned(),
                    conditions: description.get("conditions").cloned(),
                });
            }
        };
        if predicates.is_empty() {
            return error("predicate list is empty");
        }
        let objects = self.objects(objects, modifier)?;
        Ok(Combination {
            predicates: predicates.to_vec(),
            inverse: Vec::new(),
            objects,
            graphs: None,
            conditions: None,
        })
    }

    fn objects(&mut self, objects: &Value, modifier: Option<&Value>) -> Result<Vec<Value>> {
        if objects.items().is_empty() {
            return error("object list is empty");
        }
        objects
            .items()
            .iter()
            .map(|item| self.object_modifier(item, modifier))
            .collect()
    }

    fn forward_combination(&mut self, combination: &Combination) -> Result<Properties> {
        let mut groups = [Vec::new(), Vec::new()];
        for input in &combination.predicates {
            let mut predicate = self.term(input, Position::Predicate)?;
            let is_rdf_type = predicate
                .iter()
                .any(|(key, value)| *key == "rml:constant" && *value == rdf_type());
            if let Some(conditions) = &combination.conditions {
                predicate.extend(self.conditions(conditions)?);
            }
            groups[usize::from(is_rdf_type)].push(("rml:predicateMap", blank(&predicate)));
        }
        let mut properties = Vec::new();
        for (index, mut predicates) in groups.into_iter().enumerate() {
            if predicates.is_empty() {
                continue;
            }
            let position = if index == 1 {
                Position::ClassObject
            } else {
                Position::Object
            };
            for object in &combination.objects {
                if object.get("mapping").is_some() {
                    predicates.extend(
                        self.ref_objects(object)?
                            .into_iter()
                            .map(|object| ("rml:objectMap", object)),
                    );
                } else {
                    predicates.push((
                        "rml:objectMap",
                        blank(&self.normalized_term(object, position)?),
                    ));
                }
            }
            predicates.extend(self.graphs(combination.graphs.as_ref())?);
            properties.push(("rml:predicateObjectMap", blank(&predicates)));
        }
        Ok(properties)
    }

    pub fn ref_objects(&mut self, input: &Value) -> Result<Vec<String>> {
        let parents = self.parent_rules(input)?;
        let mut targets = Vec::new();
        self.term_targets(input, &mut targets)?;
        parents
            .iter()
            .map(|parent| {
                let fields = parent
                    .source
                    .as_ref()
                    .and_then(|source| self.view_fields.get(source))
                    .cloned();
                let joins = self.joins(input.get("conditions"), false, fields)?;
                Ok(ref_object(&parent.id, &joins, &targets))
            })
            .collect()
    }

    fn parent_rules(&self, input: &Value) -> Result<Vec<Rule>> {
        if input
            .mapping()?
            .iter()
            .any(|(key, _)| !matches!(key.as_str(), "mapping" | "conditions" | "targets"))
        {
            return error(
                "referencing object has term properties other than mapping, conditions or targets",
            );
        }
        let mut result = Vec::new();
        for parent in input.required("mapping")?.items() {
            let name = parent.string()?;
            let rules = self
                .mappings
                .get(name)
                .ok_or_else(|| format!("undefined mapping {name:?}"))?;
            result.extend(rules.iter().cloned());
        }
        if result.is_empty() {
            return error("referencing object has no parent mappings");
        }
        Ok(result)
    }

    fn graphs(&mut self, values: Option<&Value>) -> Result<Properties> {
        values
            .into_iter()
            .flat_map(Value::items)
            .map(|graph| Ok(("rml:graphMap", blank(&self.term(graph, Position::Graph)?))))
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn inverse(
        &mut self,
        name: &str,
        children: &[Rule],
        combination: &Combination,
        object: &Value,
        mapping_conditions: Option<&Value>,
        mapping_graphs: Option<&Value>,
        ids: &mut Vec<String>,
    ) -> Result<()> {
        let joined = object.get("mapping").is_some();
        let base = children.first().and_then(|rule| rule.base.clone());
        self.term_base.clone_from(&base);
        // For a non-reference inverse these maps are attached to each original source.
        // Forward maps already checked their expressions in each source's scope.
        self.field_scope = None;
        let mut predicates = Vec::new();
        for input in &combination.inverse {
            let mut props = self.term(input, Position::Predicate)?;
            if joined && !constant(&props) {
                return error("inverse predicate of a referencing object must be constant");
            }
            if let Some(conditions) = &combination.conditions {
                props.extend(self.conditions(conditions)?);
            }
            predicates.push(("rml:predicateMap", blank(&props)));
        }
        let mut graphs = Vec::new();
        for graph in [mapping_graphs, combination.graphs.as_ref()]
            .into_iter()
            .flatten()
            .flat_map(Value::items)
        {
            let props = self.term(graph, Position::Graph)?;
            if (joined && !constant(&props)) || anonymous(&props) {
                return error(
                    "inverse predicate requires a reusable graph value, or a constant graph for a join",
                );
            }
            graphs.push(("rml:graphMap", blank(&props)));
        }
        for child in children {
            let normalized = self.normalize_term(&child.subject, Position::Subject)?;
            let term = self.normalized_term(&normalized, Position::Subject)?;
            if anonymous(&term) {
                return error("inverse predicate requires a reusable subject value");
            }
        }

        if joined {
            if mapping_conditions.is_some() || combination.conditions.is_some() {
                return error(
                    "inverse predicate of a referencing object cannot have mapping or predicate-object conditions",
                );
            }
            let parents = self.parent_rules(object)?;
            let mut targets = Vec::new();
            self.term_targets(object, &mut targets)?;
            for (index, parent) in parents.iter().enumerate() {
                self.term_base.clone_from(&parent.base);
                self.field_scope = parent
                    .source
                    .as_ref()
                    .and_then(|source| self.view_fields.get(source))
                    .cloned();
                let mut subject = self.term(&parent.subject, Position::Subject)?;
                if anonymous(&subject) {
                    return error("inverse predicate requires a reusable parent subject value");
                }
                subject.extend(targets.clone());
                let mut properties = parent.head(subject)?;
                let mut pom = predicates.clone();
                pom.extend(graphs.clone());
                for child in children {
                    let fields = child
                        .source
                        .as_ref()
                        .and_then(|source| self.view_fields.get(source))
                        .cloned();
                    let joins = self.joins(object.get("conditions"), true, fields)?;
                    pom.push(("rml:objectMap", ref_object(&child.id, &joins, &[])));
                }
                properties.push(("rml:predicateObjectMap", blank(&pom)));
                let id = self.name(&numbered(name, parents.len(), index))?;
                self.emit(&id, &properties);
                ids.push(id);
            }
        } else {
            if object.get("datatype").is_some()
                || object.get("language").is_some()
                || object.optional_string("type")? == Some("literal")
                || (object.get("type").is_none()
                    && gather(object)?.is_none()
                    && (combination.predicates.is_empty()
                        || !self.predicates_are_rdf_type(&combination.predicates)?))
            {
                return error("inverse predicate requires an IRI or blank-node object");
            }
            let object_subject = self.normalized_term(object, Position::Subject)?;
            if anonymous(&object_subject) {
                return error("inverse predicate requires a reusable object value");
            }
            let configured_subjects = children[0].subject_count;
            let indexed_sources: Vec<_> = children.iter().step_by(configured_subjects).collect();
            for (index, child) in indexed_sources.iter().enumerate() {
                self.field_scope = child
                    .source
                    .as_ref()
                    .and_then(|source| self.view_fields.get(source))
                    .cloned();
                let mut subject = object_subject.clone();
                if let Some(conditions) = mapping_conditions {
                    subject.extend(self.conditions(conditions)?);
                }
                let mut properties = child.head(subject)?;
                let mut pom = predicates.clone();
                pom.extend(graphs.clone());
                for original in children
                    .iter()
                    .skip(index * configured_subjects)
                    .take(configured_subjects)
                {
                    let mut normalized =
                        self.normalize_term(&original.subject, Position::Subject)?;
                    if normalized.get("type").is_none()
                        && gather(&normalized)?.is_none()
                        && let Value::Mapping(entries) = &mut normalized
                    {
                        entries.push(("type".into(), crate::yaml::string("iri")));
                    }
                    pom.push((
                        "rml:objectMap",
                        blank(&self.normalized_term(&normalized, Position::Object)?),
                    ));
                }
                properties.push(("rml:predicateObjectMap", blank(&pom)));
                let id = self.name(&numbered(name, indexed_sources.len(), index))?;
                self.emit(&id, &properties);
                ids.push(id);
            }
        }
        Ok(())
    }

    fn predicates_are_rdf_type(&mut self, predicates: &[Value]) -> Result<bool> {
        for predicate in predicates {
            if !self
                .term(predicate, Position::Predicate)?
                .iter()
                .any(|(key, value)| *key == "rml:constant" && *value == rdf_type())
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

impl Rule {
    fn head(&self, subject: Properties) -> Result<Properties> {
        let mut properties = vec![
            ("a", "rml:TriplesMap".into()),
            ("rml:subjectMap", blank(&subject)),
        ];
        if let Some(source) = &self.source {
            properties.push(("rml:logicalSource", source.clone()));
        }
        if let Some(base) = &self.base {
            properties.push(("rml:baseIRI", iri(base)?));
        }
        Ok(properties)
    }
}

fn ref_object(parent: &str, joins: &Properties, targets: &[(&'static str, String)]) -> String {
    let mut props = vec![
        ("a", "rml:RefObjectMap".into()),
        ("rml:parentTriplesMap", parent.into()),
    ];
    props.extend(joins.clone());
    props.extend_from_slice(targets);
    blank(&props)
}

fn constant(props: &Properties) -> bool {
    props.iter().any(|(key, _)| *key == "rml:constant")
}

fn anonymous(props: &Properties) -> bool {
    !props.iter().any(|(key, _)| {
        matches!(
            *key,
            "rml:constant" | "rml:reference" | "rml:template" | "rml:functionExecution"
        )
    })
}
