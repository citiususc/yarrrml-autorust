use crate::Result;
use std::collections::BTreeMap;
use yaml_rust2::{
    parser::{Event, MarkedEventReceiver, Parser, Tag},
    scanner::{Marker, TScalarStyle},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Value {
    #[default]
    Null,
    Scalar(String, bool),
    List(Vec<Value>),
    Map(Vec<(String, Value)>),
}

pub static NULL: Value = Value::Null;
impl Value {
    pub fn string(s: impl Into<String>) -> Self {
        Self::Scalar(s.into(), true)
    }
    pub fn text(&self) -> Option<&str> {
        if let Self::Scalar(s, _) = self {
            Some(s)
        } else {
            None
        }
    }
    pub fn required(&self, label: &str) -> Result<&str> {
        self.text()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("{label} requires a value"))
    }
    pub fn at(&self, key: &str) -> &Self {
        self.get(key).unwrap_or(&NULL)
    }
    pub fn get(&self, key: &str) -> Option<&Self> {
        self.entries()
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }
    pub fn entries(&self) -> &[(String, Self)] {
        if let Self::Map(v) = self {
            v
        } else {
            &[]
        }
    }
    pub fn items(&self) -> &[Self] {
        if let Self::List(v) = self {
            v
        } else {
            std::slice::from_ref(self)
        }
    }
    pub fn optional_items(&self) -> &[Self] {
        if self == &Self::Null {
            &[]
        } else {
            self.items()
        }
    }
    pub fn null(&self) -> bool {
        self == &Self::Null
    }
    pub fn typed(&self) -> Option<&'static str> {
        let Self::Scalar(s, false) = self else {
            return None;
        };
        if ["true", "false", "True", "False", "TRUE", "FALSE"].contains(&s.as_str()) {
            return Some("boolean");
        }
        let digits = s.trim_start_matches(['+', '-']);
        let radix_integer = [("0x", 16), ("0o", 8)].into_iter().any(|(prefix, radix)| {
            s.strip_prefix(prefix)
                .is_some_and(|tail| !tail.is_empty() && tail.chars().all(|c| c.is_digit(radix)))
        });
        if radix_integer || !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit()) {
            return Some("integer");
        }
        if matches!(
            s.to_ascii_lowercase().as_str(),
            ".inf" | "+.inf" | "-.inf" | ".nan"
        ) || digits.contains(['e', 'E', '.']) && digits.parse::<f64>().is_ok()
        {
            return Some("double");
        }
        None
    }
}

enum Collection {
    List(Vec<Value>),
    Map {
        entries: Vec<(String, Value)>,
        key: Option<String>,
    },
}

#[derive(Default)]
struct Document {
    anchors: BTreeMap<usize, Value>,
    collections: Vec<(Collection, usize)>,
    root: Option<Value>,
    documents: usize,
    expanded: usize,
    error: Option<String>,
}

impl Document {
    fn push(&mut self, value: Value, anchor: usize) -> Result<()> {
        if anchor != 0 {
            self.anchors.insert(anchor, value.clone());
        }
        match self.collections.last_mut() {
            Some((Collection::List(items), _)) => items.push(value),
            Some((Collection::Map { entries, key }, _)) => {
                if let Some(key) = key.take() {
                    entries.push((key, value));
                } else {
                    let name = value
                        .text()
                        .filter(|_| value.typed().is_none())
                        .ok_or("YAML mapping keys must be strings")?;
                    if entries.iter().any(|(old, _)| old == name) {
                        return Err(format!("duplicate YAML key {name:?}"));
                    }
                    *key = Some(name.to_owned());
                }
            }
            None => self.root = Some(value),
        }
        Ok(())
    }

    fn alias(&mut self, anchor: usize) -> Result<()> {
        fn size(value: &Value, depth: usize) -> Result<usize> {
            if depth > 128 {
                return Err("YAML alias nesting exceeds 128 levels".into());
            }
            match value {
                Value::List(items) => items
                    .iter()
                    .try_fold(1, |sum, value| Ok(sum + size(value, depth + 1)?)),
                Value::Map(entries) => entries
                    .iter()
                    .try_fold(1, |sum, (_, value)| Ok(sum + size(value, depth + 1)?)),
                Value::Scalar(s, _) => Ok(s.len() + 1),
                Value::Null => Ok(1),
            }
        }
        let value = self
            .anchors
            .get(&anchor)
            .ok_or("unknown or recursive YAML alias")?;
        self.expanded = self.expanded.saturating_add(size(value, 0)?);
        if self.expanded > 16_000_000 {
            return Err("YAML aliases expand beyond the supported size".into());
        }
        self.push(value.clone(), 0)
    }

    fn collect(&mut self, collection: Collection, anchor: usize, tag: Option<Tag>) -> Result<()> {
        let expected = match collection {
            Collection::List(_) => "seq",
            Collection::Map { .. } => "map",
        };
        if let Some(tag) = tag {
            if core_tag(&tag) != Some(expected) {
                return Err(format!("unsupported YAML collection tag {tag:?}"));
            }
        }
        if self.collections.len() >= 128 {
            return Err("YAML nesting exceeds 128 levels".into());
        }
        self.collections.push((collection, anchor));
        Ok(())
    }

    fn event(&mut self, event: Event) -> Result<()> {
        match event {
            Event::DocumentStart => {
                self.documents += 1;
                if self.documents > 1 {
                    return Err("expected one YAML document".into());
                }
            }
            Event::Scalar(text, style, anchor, tag) => {
                self.push(scalar(text, style, tag)?, anchor)?
            }
            Event::Alias(anchor) => self.alias(anchor)?,
            Event::SequenceStart(anchor, tag) => {
                self.collect(Collection::List(Vec::new()), anchor, tag)?
            }
            Event::MappingStart(anchor, tag) => self.collect(
                Collection::Map {
                    entries: Vec::new(),
                    key: None,
                },
                anchor,
                tag,
            )?,
            Event::SequenceEnd | Event::MappingEnd => {
                let (collection, anchor) = self
                    .collections
                    .pop()
                    .ok_or("unexpected end of YAML collection")?;
                let value = match collection {
                    Collection::List(items) => Value::List(items),
                    Collection::Map { entries, .. } => Value::Map(entries),
                };
                self.push(value, anchor)?;
            }
            _ => {}
        }
        Ok(())
    }
}

impl MarkedEventReceiver for Document {
    fn on_event(&mut self, event: Event, marker: Marker) {
        if self.error.is_none() {
            if let Err(error) = self.event(event) {
                self.error = Some(format!("line {}: {error}", marker.line()));
            }
        }
    }
}

fn core_tag(tag: &Tag) -> Option<&str> {
    matches!(tag.handle.as_str(), "!!" | "tag:yaml.org,2002:").then_some(tag.suffix.as_str())
}

fn scalar(text: String, style: TScalarStyle, tag: Option<Tag>) -> Result<Value> {
    let null = matches!(text.as_str(), "" | "~" | "null" | "Null" | "NULL");
    if let Some(tag) = tag {
        let value = Value::Scalar(text, false);
        return match core_tag(&tag) {
            Some("str") => Ok(Value::string(value.text().unwrap())),
            Some("null") if null => Ok(Value::Null),
            Some("int") if value.typed() == Some("integer") => Ok(value),
            Some("float") if value.typed() == Some("double") => Ok(value),
            Some("bool") if value.typed() == Some("boolean") => Ok(value),
            _ => Err(format!("invalid scalar for YAML tag {tag:?}")),
        };
    }
    if style == TScalarStyle::Plain {
        Ok(if null {
            Value::Null
        } else {
            Value::Scalar(text, false)
        })
    } else {
        Ok(Value::string(text))
    }
}

pub fn parse(input: &str) -> Result<Value> {
    let mut document = Document::default();
    let result = Parser::new_from_str(input).load(&mut document, true);
    if let Some(error) = document.error {
        return Err(error);
    }
    result.map_err(|error| error.to_string())?;
    Ok(document.root.unwrap_or_default())
}
