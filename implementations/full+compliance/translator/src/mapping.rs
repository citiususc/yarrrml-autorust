use super::*;
use terms::{as_term_map, decorated, Expression, Position};

#[derive(Clone)]
pub struct Mapping {
    name: String,
    value: Value,
    subjects: Vec<Value>,
    sources: Vec<Option<NamedOrBlankNode>>,
    ids: Vec<NamedOrBlankNode>,
    base: Option<String>,
}

struct Combination {
    forward: Value,
    inverse: Value,
    objects: Vec<Value>,
    graphs: Option<Value>,
    conditions: Value,
}

impl Compiler {
    pub fn compile(&mut self, doc: &Value) -> Result<()> {
        self.validate_keys(
            doc,
            &[
                "prefixes", "base", "ruleBase", "sources", "targets", "mappings", "authors",
            ],
            "document",
        );
        let base = absolute(doc.get("base"), "base")?;
        self.io_definitions(doc)?;
        let mappings = get(doc, "mappings");
        if !matches!(mappings, Value::Map(_) | Value::Null) {
            return Err("mappings must be a YAML mapping".into());
        }
        if mappings.entries().is_empty() {
            self.warn("document has no mappings");
        }
        let sources = get(doc, "sources");
        for (_, value) in doc.entries() {
            if std::ptr::eq(value, sources) {
                self.write_named_sources()?;
            } else if std::ptr::eq(value, mappings) {
                for (name, value) in mappings.entries() {
                    self.register_mapping(name, value, base.as_deref())?;
                }
            }
        }
        let mappings = self.maps.clone();
        let mut inverse_ids = Vec::new();
        for mapping in &mappings {
            inverse_ids.extend(self.write_mapping(mapping)?);
        }
        let authors = get(doc, "authors");
        if !authors.optional_items().is_empty() {
            self.authors(
                authors,
                mappings
                    .iter()
                    .flat_map(|m| m.ids.iter().cloned())
                    .chain(inverse_ids),
            )?;
        }
        Ok(())
    }

    fn register_mapping(&mut self, name: &str, value: &Value, base: Option<&str>) -> Result<()> {
        if value.entries().is_empty() {
            return Err(format!("mapping {name:?} has no content"));
        }
        self.validate_keys(
            value,
            &[
                "sources",
                "subjects",
                "predicateobjects",
                "graphs",
                "conditions",
                "base",
            ],
            "mapping",
        );
        let sources = self.mapping_sources(get(value, "sources"))?;
        let subjects = get(value, "subjects").items().to_vec();
        if subjects.is_empty() {
            return Err(format!("mapping {name:?} has no subjects"));
        }
        let count = sources
            .len()
            .checked_mul(subjects.len())
            .ok_or("too many triples maps")?;
        let ids = (0..count)
            .map(|i| self.named(&indexed(name, i, count)))
            .collect::<Result<_>>()?;
        let base = absolute(value.get("base"), "mapping base")?.or_else(|| base.map(str::to_owned));
        self.maps.push(Mapping {
            name: name.into(),
            value: value.clone(),
            subjects,
            sources,
            ids,
            base,
        });
        Ok(())
    }

    fn combinations(&mut self, mapping: &Mapping) -> Result<Vec<Combination>> {
        let v = get(&mapping.value, "predicateobjects");
        let mut combinations = Vec::new();
        for po in v.optional_items() {
            let (forward, inverse, objects, annotation, graphs, conditions) = match po {
                Value::List(items) if (2..=3).contains(&items.len()) => (
                    items[0].clone(),
                    Value::Null,
                    &items[1],
                    items.get(2).unwrap_or(&NULL),
                    None,
                    Value::Null,
                ),
                Value::List(_) => {
                    return Err("predicate-object shortcut needs two or three items".into())
                }
                Value::Map(_) => {
                    self.validate_keys(
                        po,
                        &[
                            "predicates",
                            "inversepredicates",
                            "objects",
                            "graphs",
                            "conditions",
                        ],
                        "predicate-object combination",
                    );
                    (
                        get(po, "predicates").clone(),
                        get(po, "inversepredicates").clone(),
                        get(po, "objects"),
                        &NULL,
                        property(po, "graphs").cloned(),
                        get(po, "conditions").clone(),
                    )
                }
                _ => return Err("invalid predicate-object combination".into()),
            };
            if forward.optional_items().is_empty() && inverse.optional_items().is_empty() {
                return Err(
                    "predicate-object combination requires predicates or inverse predicates".into(),
                );
            }
            if objects.optional_items().is_empty() {
                return Err("predicate-object combination requires objects".into());
            }
            let objects = objects
                .items()
                .iter()
                .map(|o| decorated(o, annotation))
                .collect::<Result<_>>()?;
            combinations.push(Combination {
                forward,
                inverse,
                objects,
                graphs,
                conditions,
            });
        }
        Ok(combinations)
    }

    fn write_mapping(&mut self, mapping: &Mapping) -> Result<Vec<NamedOrBlankNode>> {
        let combinations = self.combinations(mapping)?;
        let base = mapping.base.as_deref();
        let conditions = get(&mapping.value, "conditions");
        let graphs = property(&mapping.value, "graphs");
        for (si, source) in mapping.sources.iter().enumerate() {
            for (i, subject) in mapping.subjects.iter().enumerate() {
                let before = self.references;
                let id = &mapping.ids[si * mapping.subjects.len() + i];
                let source = if i == 0 {
                    source.clone()
                } else {
                    self.copy_source(source)
                };
                let subject =
                    self.triples_map(id, source.as_ref(), base, subject, graphs, conditions)?;
                for combination in &combinations {
                    self.forward(id, combination, base)?;
                }
                if source.is_none() && before != self.references {
                    self.warn(format!(
                        "mapping {:?} uses references without a source",
                        mapping.name
                    ));
                }
                self.add(id, "subjectMap", subject);
            }
        }
        self.inverse(mapping, &combinations)
    }

    fn triples_map(
        &mut self,
        id: &NamedOrBlankNode,
        source: Option<&NamedOrBlankNode>,
        base: Option<&str>,
        subject: &Value,
        graphs: Option<&Value>,
        conditions: &Value,
    ) -> Result<NamedOrBlankNode> {
        self.kind(id, "TriplesMap");
        if let Some(source) = source {
            self.add(id, "logicalSource", source.clone());
        }
        if let Some(base) = base {
            self.add(id, "baseIRI", iri(base));
        }
        let subject = self.term(subject, Position::Subject, base, conditions)?;
        self.graphs(&subject, graphs, base)?;
        Ok(subject)
    }

    fn graphs(
        &mut self,
        parent: &NamedOrBlankNode,
        graphs: Option<&Value>,
        base: Option<&str>,
    ) -> Result<()> {
        if let Some(graphs) = graphs {
            for value in graphs.items() {
                let graph = self.term(value, Position::Graph, base, &NULL)?;
                self.add(parent, "graphMap", graph);
            }
        }
        Ok(())
    }

    fn is_class(&self, predicate: &Value) -> Result<bool> {
        if let Some(s) = self.term_value(predicate).text() {
            return Ok(
                s == "a" || self.expression(s)? == Expression::Constant(format!("{RDF}type"))
            );
        }
        Ok(false)
    }

    fn forward(
        &mut self,
        id: &NamedOrBlankNode,
        combination: &Combination,
        base: Option<&str>,
    ) -> Result<()> {
        let mut predicates = [Vec::new(), Vec::new()];
        for p in combination.forward.optional_items() {
            predicates[usize::from(self.is_class(p)?)].push(p);
        }
        for (group, predicates) in predicates.into_iter().enumerate() {
            if predicates.is_empty() {
                continue;
            }
            let pom = self.new_blank();
            let position = if group == 1 {
                Position::Class
            } else {
                Position::Object
            };
            for p in predicates {
                let predicate = self.term(p, Position::Predicate, base, &combination.conditions)?;
                self.add(&pom, "predicateMap", predicate);
            }
            for o in &combination.objects {
                if !o.at("mapping").null() {
                    for object in self.ref_objects(o, None, false)? {
                        self.add(&pom, "objectMap", object);
                    }
                } else {
                    let object = self.term(o, position, base, &NULL)?;
                    self.add(&pom, "objectMap", object);
                }
            }
            self.graphs(&pom, combination.graphs.as_ref(), base)?;
            self.add(id, "predicateObjectMap", pom);
        }
        Ok(())
    }

    fn find_mapping(&self, value: &Value) -> Result<&Mapping> {
        let name = value.required("referenced mapping")?;
        self.maps
            .iter()
            .find(|m| m.name == name)
            .ok_or_else(|| format!("undefined mapping {name:?}"))
    }

    pub fn ref_objects(
        &mut self,
        value: &Value,
        reverse: Option<&Mapping>,
        swap: bool,
    ) -> Result<Vec<NamedOrBlankNode>> {
        let mut ids = Vec::new();
        if let Some(mapping) = reverse {
            ids.extend(mapping.ids.iter().cloned());
        } else {
            for name in value.at("mapping").items() {
                ids.extend(self.find_mapping(name)?.ids.iter().cloned());
            }
        }
        if ids.is_empty() {
            return Err("referencing object requires at least one mapping".into());
        }
        let mut objects = Vec::new();
        for id in ids {
            let object = self.new_blank();
            self.add(&object, "parentTriplesMap", id);
            self.join_conditions(&object, get(value, "conditions"), swap)?;
            for target in self.term_targets(get(value, "targets"))? {
                self.add(&object, "logicalTarget", target);
            }
            objects.push(object);
        }
        Ok(objects)
    }

    fn copy_source(&mut self, source: &Option<NamedOrBlankNode>) -> Option<NamedOrBlankNode> {
        source
            .as_ref()
            .map(|source| self.copy_blank(source, &mut BTreeMap::new()))
    }

    fn copy_blank(
        &mut self,
        source: &NamedOrBlankNode,
        copies: &mut BTreeMap<String, NamedOrBlankNode>,
    ) -> NamedOrBlankNode {
        let NamedOrBlankNode::BlankNode(blank) = source else {
            return source.clone();
        };
        if let Some(copy) = copies.get(blank.as_str()) {
            return copy.clone();
        }
        let copy = self.new_blank();
        copies.insert(blank.as_str().into(), copy.clone());
        let properties: Vec<_> = self
            .triples
            .triples_for_subject(source.as_ref())
            .map(|triple| (triple.predicate.into_owned(), triple.object.into_owned()))
            .collect();
        for (predicate, object) in properties {
            let object = match object {
                Term::BlankNode(blank) => self.copy_blank(&blank.into(), copies).into(),
                other => other,
            };
            self.triple(&copy, predicate, object);
        }
        copy
    }

    fn require_reusable(&self, value: &Value, position: Position) -> Result<()> {
        if (self.term_type(value, position)? == "blank" || terms::gather(value).is_some())
            && self.term_value(value).null()
        {
            return Err(
                "inverse predicate requires a value for every blank node, collection, or container"
                    .into(),
            );
        }
        Ok(())
    }

    fn inverse(
        &mut self,
        mapping: &Mapping,
        combinations: &[Combination],
    ) -> Result<Vec<NamedOrBlankNode>> {
        let mut index = 0;
        let mut ids = Vec::new();
        let mapping_conditions = get(&mapping.value, "conditions");
        let mapping_graphs = property(&mapping.value, "graphs");
        let base = mapping.base.as_deref();
        for combination in combinations {
            let inverse = combination.inverse.optional_items();
            if inverse.is_empty() {
                continue;
            }
            let graphs = combination.graphs.as_ref();
            for graph in [mapping_graphs, graphs]
                .into_iter()
                .flatten()
                .flat_map(Value::items)
            {
                self.require_reusable(graph, Position::Graph)?;
            }
            for subject in &mapping.subjects {
                self.require_reusable(subject, Position::Subject)?;
            }
            for object in &combination.objects {
                let name = format!("{}_inverse_{index}", mapping.name);
                index += 1;
                if !object.at("mapping").null() {
                    if !mapping_conditions.null() || !combination.conditions.null() {
                        return Err("inverse predicate with a referencing object cannot have mapping or combination conditions".into());
                    }
                    for value in [mapping_graphs, graphs]
                        .into_iter()
                        .flatten()
                        .flat_map(Value::items)
                        .chain(inverse)
                    {
                        if !self.is_constant(value)? {
                            return Err("inverse predicates and graphs for a referencing object must be constant".into());
                        }
                    }
                    let others = object
                        .at("mapping")
                        .items()
                        .iter()
                        .map(|n| self.find_mapping(n).cloned())
                        .collect::<Result<Vec<_>>>()?;
                    let total = others.iter().map(|m| m.ids.len()).sum();
                    let mut i = 0;
                    for other in others {
                        let other_base = other.base.as_deref();
                        for source in &other.sources {
                            for subject in &other.subjects {
                                self.require_reusable(subject, Position::Subject)?;
                                let id = self.named(&indexed(&name, i, total))?;
                                i += 1;
                                let source = self.copy_source(source);
                                let subject = self.triples_map(
                                    &id,
                                    source.as_ref(),
                                    other_base,
                                    subject,
                                    mapping_graphs,
                                    get(&other.value, "conditions"),
                                )?;
                                self.add(&id, "subjectMap", subject);
                                let pom = self.new_blank();
                                for pred in inverse {
                                    let p = self.term(pred, Position::Predicate, base, &NULL)?;
                                    self.add(&pom, "predicateMap", p);
                                }
                                for reverse in self.ref_objects(object, Some(mapping), true)? {
                                    self.add(&pom, "objectMap", reverse);
                                }
                                self.graphs(&pom, graphs, base)?;
                                self.add(&id, "predicateObjectMap", pom);
                                ids.push(id);
                            }
                        }
                    }
                } else {
                    let class_only = !combination.forward.null()
                        && combination
                            .forward
                            .items()
                            .iter()
                            .map(|p| self.is_class(p))
                            .collect::<Result<Vec<_>>>()?
                            .into_iter()
                            .all(|is_class| is_class);
                    let position = if class_only {
                        Position::Class
                    } else {
                        Position::Object
                    };
                    let ty = self.term_type(object, position)?;
                    if ty == "literal" {
                        return Err("inverse predicate cannot have a literal object".into());
                    }
                    self.require_reusable(object, position)?;
                    let inverse_subject = with_type(
                        object,
                        ty,
                        &["conditions", "condition", "c", "datatype", "language"],
                    );
                    for (i, source) in mapping.sources.iter().enumerate() {
                        let id = self.named(&indexed(&name, i, mapping.sources.len()))?;
                        let source = self.copy_source(source);
                        let subject = self.triples_map(
                            &id,
                            source.as_ref(),
                            base,
                            &inverse_subject,
                            mapping_graphs,
                            mapping_conditions,
                        )?;
                        self.conditions(&subject, &combination.conditions)?;
                        self.conditions(&subject, get(object, "conditions"))?;
                        self.add(&id, "subjectMap", subject);
                        let pom = self.new_blank();
                        for predicate in inverse {
                            let pred = self.term(predicate, Position::Predicate, base, &NULL)?;
                            self.add(&pom, "predicateMap", pred);
                        }
                        for value in &mapping.subjects {
                            let ty = self.term_type(value, Position::Subject)?;
                            let reverse = with_type(value, ty, &[]);
                            let reverse = self.term(&reverse, Position::Object, base, &NULL)?;
                            self.add(&pom, "objectMap", reverse);
                        }
                        self.graphs(&pom, graphs, base)?;
                        self.add(&id, "predicateObjectMap", pom);
                        ids.push(id);
                    }
                }
            }
        }
        Ok(ids)
    }

    fn authors(
        &mut self,
        authors: &Value,
        ids: impl Iterator<Item = NamedOrBlankNode>,
    ) -> Result<()> {
        let node = self.named("rules")?;
        self.triple(&node, rdf("type"), iri("http://rdfs.org/ns/void#Dataset"));
        for author in authors.items() {
            self.validate_keys(author, &["name", "email", "website"], "author");
            let contributor = if let Some(s) = author
                .text()
                .filter(|s| scheme(s) && !s.contains(char::is_whitespace))
            {
                iri(s).into()
            } else {
                let (name, email, web) = if let Some(s) = author.text() {
                    author_parts(s)?
                } else {
                    (
                        author.at("name").text(),
                        author.at("email").text(),
                        author.at("website").text(),
                    )
                };
                if name.is_none() && email.is_none() && web.is_none() {
                    return Err("author needs a name, email or website".into());
                }
                let id = self.new_blank();
                self.triple(&id, rdf("type"), iri(&format!("{FOAF}Person")));
                if let Some(name) = name {
                    self.triple(&id, iri(&format!("{RDFS}label")), literal(name));
                }
                if let Some(email) = email {
                    self.triple(
                        &id,
                        iri(&format!("{FOAF}mbox")),
                        iri(&format!("mailto:{email}")),
                    );
                }
                if let Some(web) = web {
                    self.triple(&id, iri(&format!("{FOAF}homepage")), iri(web));
                }
                id
            };
            self.triple(
                &node,
                iri("http://purl.org/dc/terms/contributor"),
                contributor,
            );
        }
        for id in ids {
            self.triple(&node, iri("http://rdfs.org/ns/void#exampleResource"), id);
        }
        Ok(())
    }
}

fn author_parts(s: &str) -> Result<(Option<&str>, Option<&str>, Option<&str>)> {
    let (main, website) = if let Some((name, website)) = s.split_once('(') {
        (
            name.trim_end(),
            Some(
                website
                    .strip_suffix(')')
                    .ok_or("unterminated author website")?,
            ),
        )
    } else {
        (s, None)
    };
    let (name, email) = if let Some((name, email)) = main.split_once('<') {
        (
            name.trim_end(),
            Some(email.strip_suffix('>').ok_or("unterminated author email")?),
        )
    } else {
        (main.trim(), None)
    };
    Ok(((!name.is_empty()).then_some(name), email, website))
}

fn with_type(v: &Value, ty: &str, omit: &[&str]) -> Value {
    let mut entries = as_term_map(v);
    entries.retain(|(k, _)| k != "type" && !omit.contains(&k.as_str()));
    entries.push(("type".into(), Value::string(ty)));
    Value::Map(entries)
}
