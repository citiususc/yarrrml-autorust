use crate::source::Source;
use crate::term::{Position, Term};
use crate::*;
use yaml::required;

struct Mapping {
    name: String,
    base: Option<String>,
    sources: Vec<Option<Source>>,
    subjects: Vec<Term>,
    graphs: Vec<Term>,
    conditions: Option<Value>,
    combinations: Vec<Combination>,
}

struct Combination {
    predicates: Vec<Term>,
    inverse: Vec<Term>,
    objects: Vec<Term>,
    type_objects: Option<Vec<Term>>,
    graphs: Vec<Term>,
    conditions: Option<Value>,
}

impl Translator {
    pub(crate) fn mappings(&mut self, value: Option<&Value>) -> Result<()> {
        let definitions = value.map(|value| value.map("mappings")).transpose()?;
        let Some(definitions) = definitions.filter(|map| !map.is_empty()) else {
            self.warn("document has no mappings");
            return Ok(());
        };
        let mut mappings = Vec::new();
        for (name, value) in definitions {
            let mapping = self
                .mapping(name, value)
                .map_err(|error| format!("mapping {name:?}: {error}"))?;
            let count = mapping.sources.len() * mapping.subjects.len();
            let ids = (0..count)
                .map(|index| self.rule(&numbered(name, index, count)))
                .collect::<Result<Vec<_>>>()?;
            self.mapping_ids.insert(name.clone(), ids);
            mappings.push(mapping);
        }

        let document_base = self.base.clone();
        for mapping in &mappings {
            self.base = mapping.base.clone().or_else(|| document_base.clone());
            self.emit_mapping(mapping)
                .map_err(|error| format!("mapping {:?}: {error}", mapping.name))?;
        }
        for mapping in &mappings {
            self.emit_inverses(mapping, &mappings, document_base.as_deref())
                .map_err(|error| format!("inverse rules of mapping {:?}: {error}", mapping.name))?;
        }
        self.base = document_base;
        Ok(())
    }

    fn mapping(&mut self, name: &str, value: &Value) -> Result<Mapping> {
        if *value == Value::Null || matches!(value, Value::Map(map) if map.is_empty()) {
            return error("mapping has no content");
        }
        let map = self.keys(
            value,
            "mapping",
            &[
                "base",
                "sources",
                "subjects",
                "graphs",
                "predicateobjects",
                "conditions",
            ],
        )?;
        self.source_owner = Some((false, name.to_owned()));
        let sources = match get(&map, "sources") {
            Some(value) => {
                let sources = self.resolve_sources(value)?;
                if sources.is_empty() {
                    return error("sources must name or describe at least one source");
                }
                sources.into_iter().map(Some).collect()
            }
            None => vec![None],
        };
        self.source_owner = None;
        let subjects = self.terms(
            Some(get(&map, "subjects").unwrap_or(&Value::Null)),
            Position::Subject,
        )?;
        if subjects.is_empty() {
            return error("subjects cannot be an empty sequence");
        }
        let mut combinations = Vec::new();
        if let Some(value) = get(&map, "predicateobjects") {
            for value in value.sequence("predicateobjects")? {
                combinations.push(self.combination(value)?);
            }
        }
        Ok(Mapping {
            name: name.into(),
            base: absolute_property(&map, "base")?,
            sources,
            subjects,
            graphs: self.terms(get(&map, "graphs"), Position::Graph)?,
            conditions: get(&map, "conditions").cloned(),
            combinations,
        })
    }

    fn combination(&mut self, value: &Value) -> Result<Combination> {
        let map;
        let (predicates, objects, inverse, graphs, conditions, decoration) = match value {
            Value::List(items) => {
                let [predicates, objects, rest @ ..] = items.as_slice() else {
                    return error("predicate-object shorthand requires predicates and objects");
                };
                if rest.len() > 1 {
                    return error("predicate-object shorthand has more than three entries");
                }
                (Some(predicates), objects, None, None, None, rest.first())
            }
            _ => {
                map = self.keys(
                    value,
                    "predicate-object combination",
                    &[
                        "predicates",
                        "objects",
                        "inversepredicates",
                        "graphs",
                        "conditions",
                    ],
                )?;
                (
                    get(&map, "predicates"),
                    required(&map, "objects")?,
                    get(&map, "inversepredicates"),
                    get(&map, "graphs"),
                    get(&map, "conditions"),
                    None,
                )
            }
        };
        let predicates = self.terms(predicates, Position::Predicate)?;
        let inverse = self.terms(inverse, Position::Predicate)?;
        if predicates.is_empty() && inverse.is_empty() {
            return error("predicate-object combination requires a predicate or inverse predicate");
        }
        let type_predicate = predicates.iter().any(Term::rdf_type);
        let ordinary_predicate = predicates.iter().any(|predicate| !predicate.rdf_type());
        let position = if type_predicate && !ordinary_predicate {
            Position::TypeObject
        } else {
            Position::Object
        };
        let objects_parsed = self.objects(objects, position, decoration)?;
        if objects_parsed.is_empty() {
            return error("predicate-object combination requires an object");
        }
        let type_objects = if type_predicate && ordinary_predicate {
            Some(self.objects(objects, Position::TypeObject, decoration)?)
        } else {
            None
        };
        Ok(Combination {
            predicates,
            inverse,
            objects: objects_parsed,
            type_objects,
            graphs: self.terms(graphs, Position::Graph)?,
            conditions: conditions.cloned(),
        })
    }

    fn terms(&mut self, value: Option<&Value>, position: Position) -> Result<Vec<Term>> {
        value
            .into_iter()
            .flat_map(Value::items)
            .map(|value| self.term(value, position, None))
            .collect()
    }

    fn emit_mapping(&mut self, mapping: &Mapping) -> Result<()> {
        let ids = self.mapping_ids[&mapping.name].clone();
        for (index, (source, subject)) in mapping
            .sources
            .iter()
            .flat_map(|source| {
                mapping
                    .subjects
                    .iter()
                    .map(move |subject| (source.as_ref(), subject))
            })
            .enumerate()
        {
            let before = self.references;
            let tm = &ids[index];
            self.triples_map(
                tm,
                source,
                subject,
                &mapping.graphs,
                &[mapping.conditions.as_ref()],
            )?;
            for combination in &mapping.combinations {
                self.emit_combination(tm, combination)?;
            }
            if source.is_none() && self.references > before {
                self.warn(format!(
                    "mapping {:?} uses references without a source",
                    mapping.name
                ));
            }
        }
        Ok(())
    }

    fn triples_map(
        &mut self,
        tm: &str,
        source: Option<&Source>,
        subject: &Term,
        graphs: &[Term],
        conditions: &[Option<&Value>],
    ) -> Result<()> {
        self.class(tm, &format!("{RML}TriplesMap"));
        self.triples_maps.push(tm.to_owned());
        if let Some(source) = source {
            let source = self.source_node(source)?;
            self.rml(tm, "logicalSource", &source);
        }
        if let Some(base) = &self.base {
            self.rml(tm, "baseIRI", &iri(base));
        }
        let subject = self.term_map(subject, Position::Subject)?;
        for condition in conditions {
            self.add_conditions(&subject, *condition)?;
        }
        self.graphs(&subject, graphs)?;
        self.rml(tm, "subjectMap", &subject);
        Ok(())
    }

    fn graphs(&mut self, node: &str, graphs: &[Term]) -> Result<()> {
        for graph in graphs {
            let graph = self.term_map(graph, Position::Graph)?;
            self.rml(node, "graphMap", &graph);
        }
        Ok(())
    }

    fn pom<'a>(
        &mut self,
        tm: &str,
        predicates: impl Iterator<Item = &'a Term>,
        graphs: &[Term],
        conditions: Option<&Value>,
    ) -> Result<String> {
        let pom = self.node();
        for predicate in predicates {
            let predicate = self.term_map(predicate, Position::Predicate)?;
            self.add_conditions(&predicate, conditions)?;
            self.rml(&pom, "predicateMap", &predicate);
        }
        self.graphs(&pom, graphs)?;
        self.rml(tm, "predicateObjectMap", &pom);
        Ok(pom)
    }

    fn emit_combination(&mut self, tm: &str, combination: &Combination) -> Result<()> {
        if combination.predicates.is_empty() {
            return Ok(());
        }
        let conditions = combination.conditions.as_ref();
        if let Some(type_objects) = &combination.type_objects {
            for (is_type, objects) in [(false, &combination.objects), (true, type_objects)] {
                let predicates = combination
                    .predicates
                    .iter()
                    .filter(|predicate| predicate.rdf_type() == is_type);
                let pom = self.pom(tm, predicates, &combination.graphs, conditions)?;
                self.link_objects(&pom, objects)?;
            }
        } else {
            let pom = self.pom(
                tm,
                combination.predicates.iter(),
                &combination.graphs,
                conditions,
            )?;
            self.link_objects(&pom, &combination.objects)?;
        }
        Ok(())
    }

    fn link_objects(&mut self, pom: &str, objects: &[Term]) -> Result<()> {
        for object in objects {
            for object in self.object_maps(object)? {
                self.rml(pom, "objectMap", &object);
            }
        }
        Ok(())
    }

    fn emit_inverses(
        &mut self,
        mapping: &Mapping,
        mappings: &[Mapping],
        document_base: Option<&str>,
    ) -> Result<()> {
        let mut object_index = 0;
        for combination in &mapping.combinations {
            if combination.inverse.is_empty() {
                continue;
            }
            if mapping
                .subjects
                .iter()
                .chain(&mapping.graphs)
                .chain(&combination.graphs)
                .any(Term::anonymous)
            {
                return error(
                    "inverse predicates require a value for blank subjects, graphs, and collections",
                );
            }
            for object in &combination.objects {
                let name = format!("{}_inverse_{object_index}", mapping.name);
                object_index += 1;
                if object.parents.is_empty() {
                    if object.literal() || object.anonymous() {
                        return error(
                            "inverse predicates require an IRI object or a blank object with a value",
                        );
                    }
                    self.base = mapping.base.as_deref().or(document_base).map(str::to_owned);
                    let subject = object.inverse_subject();
                    for (index, source) in mapping.sources.iter().enumerate() {
                        let tm = self.rule(&numbered(&name, index, mapping.sources.len()))?;
                        self.triples_map(
                            &tm,
                            source.as_ref(),
                            &subject,
                            &mapping.graphs,
                            &[
                                mapping.conditions.as_ref(),
                                combination.conditions.as_ref(),
                                object.conditions(),
                            ],
                        )?;
                        let pom =
                            self.pom(&tm, combination.inverse.iter(), &combination.graphs, None)?;
                        self.link_objects(&pom, &mapping.subjects)?;
                    }
                    continue;
                }

                if mapping.conditions.is_some() || combination.conditions.is_some() {
                    return error(
                        "inverse reference cannot depend on conditions of its child mapping or combination",
                    );
                }
                if mapping
                    .graphs
                    .iter()
                    .chain(&combination.graphs)
                    .chain(&combination.inverse)
                    .any(|term| !term.constant())
                {
                    return error(
                        "inverse reference requires constant graphs and inverse predicates",
                    );
                }
                let parent_name = &object.parents[0];
                let parent = mappings
                    .iter()
                    .find(|mapping| &mapping.name == parent_name)
                    .ok_or_else(|| format!("undefined mapping {parent_name:?}"))?;
                let count = parent.sources.len() * parent.subjects.len();
                self.base = mapping.base.as_deref().or(document_base).map(str::to_owned);
                let graphs = self.resolve_constant_terms(&mapping.graphs)?;
                let combination_graphs = self.resolve_constant_terms(&combination.graphs)?;
                let predicates = self.resolve_constant_terms(&combination.inverse)?;
                self.base = parent.base.as_deref().or(document_base).map(str::to_owned);

                for (index, (source, subject)) in parent
                    .sources
                    .iter()
                    .flat_map(|source| {
                        parent
                            .subjects
                            .iter()
                            .map(move |subject| (source.as_ref(), subject))
                    })
                    .enumerate()
                {
                    if subject.anonymous() {
                        return error(
                            "inverse reference requires a value for a blank parent subject or collection",
                        );
                    }
                    let tm = self.rule(&numbered(&name, index, count))?;
                    self.triples_map(&tm, source, subject, &graphs, &[parent.conditions.as_ref()])?;
                    let pom = self.pom(&tm, predicates.iter(), &combination_graphs, None)?;
                    for object in self.ref_maps(
                        std::slice::from_ref(&mapping.name),
                        object.conditions(),
                        true,
                        None,
                    )? {
                        self.rml(&pom, "objectMap", &object);
                    }
                }
            }
        }
        Ok(())
    }
}

fn numbered(name: &str, index: usize, count: usize) -> String {
    if count > 1 {
        format!("{name}_{index}")
    } else {
        name.into()
    }
}
