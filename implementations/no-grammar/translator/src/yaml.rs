use crate::{Result, error};
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;
use yaml_rust2::parser::{Event, MarkedEventReceiver, Parser};
use yaml_rust2::scanner::{Marker, TScalarStyle};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Value {
    #[default]
    Null,
    Scalar(String, ScalarKind),
    List(Vec<Value>),
    Map(Vec<(String, Value)>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScalarKind {
    String,
    Boolean,
    Integer,
    Double,
}

impl ScalarKind {
    pub fn datatype(self) -> Option<&'static str> {
        match self {
            Self::String => None,
            Self::Boolean => Some("boolean"),
            Self::Integer => Some("integer"),
            Self::Double => Some("double"),
        }
    }
}

pub type Map = Vec<(String, Value)>;

impl Value {
    pub fn string(s: impl Into<String>) -> Self {
        Self::Scalar(s.into(), ScalarKind::String)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Scalar(s, ScalarKind::String) => Some(s),
            _ => None,
        }
    }

    pub fn text(&self, label: &str) -> Result<&str> {
        self.as_str()
            .ok_or_else(|| format!("{label} must be a string"))
    }

    pub fn map(&self, label: &str) -> Result<&Map> {
        match self {
            Self::Map(map) => Ok(map),
            _ => error(format!("{label} must be a mapping")),
        }
    }

    pub fn items(&self) -> &[Self] {
        match self {
            Self::List(items) => items,
            other => std::slice::from_ref(other),
        }
    }

    pub fn sequence(&self, label: &str) -> Result<&[Self]> {
        match self {
            Self::List(items) => Ok(items),
            _ => error(format!("{label} must be a sequence")),
        }
    }

    pub fn truth(&self, label: &str) -> Result<bool> {
        match self {
            Self::Scalar(value, ScalarKind::Boolean) => Ok(value == "true"),
            _ => error(format!("{label} must be a boolean")),
        }
    }
}

pub fn get<'a>(map: &'a Map, key: &str) -> Option<&'a Value> {
    map.iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
}

pub fn required<'a>(map: &'a Map, key: &str) -> Result<&'a Value> {
    get(map, key)
        .filter(|v| **v != Value::Null)
        .ok_or_else(|| format!("missing {key}"))
}

pub fn property<'a>(map: &'a Map, key: &str) -> Result<Option<&'a str>> {
    get(map, key).map(|value| value.text(key)).transpose()
}

static INTEGER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[+-]?[0-9]+|0o[0-7]+|0x[0-9a-fA-F]+)$").unwrap());
static DOUBLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?$").unwrap()
});

fn scalar(
    mut text: String,
    style: TScalarStyle,
    tag: Option<yaml_rust2::parser::Tag>,
) -> Result<Value> {
    use ScalarKind::*;
    let original = text.clone();
    let kind = if text.is_empty() || matches!(text.as_str(), "~" | "null" | "Null" | "NULL") {
        None
    } else if matches!(
        text.as_str(),
        "true" | "True" | "TRUE" | "false" | "False" | "FALSE"
    ) {
        text.make_ascii_lowercase();
        Some(Boolean)
    } else if INTEGER.is_match(&text) {
        Some(Integer)
    } else if DOUBLE.is_match(&text) {
        Some(Double)
    } else {
        match text.as_str() {
            ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => {
                text = "INF".into();
                Some(Double)
            }
            "-.inf" | "-.Inf" | "-.INF" => {
                text = "-INF".into();
                Some(Double)
            }
            ".nan" | ".NaN" | ".NAN" => {
                text = "NaN".into();
                Some(Double)
            }
            _ => Some(String),
        }
    };
    let requested = match tag {
        Some(tag) if tag.handle == "tag:yaml.org,2002:" || tag.handle == "!!" => {
            match tag.suffix.as_str() {
                "str" => Some(String),
                "int" if kind == Some(Integer) => Some(Integer),
                "float" if matches!(kind, Some(Integer | Double)) => Some(Double),
                "bool" if kind == Some(Boolean) => Some(Boolean),
                "null" if kind.is_none() => None,
                _ => return error(format!("invalid scalar for YAML tag {}", tag.suffix)),
            }
        }
        Some(tag) if tag.handle == "!" && tag.suffix.is_empty() => Some(String),
        Some(_) => return error("unsupported YAML tag"),
        None if style == TScalarStyle::Plain => kind,
        None => Some(String),
    };
    Ok(requested.map_or(Value::Null, |kind| {
        Value::Scalar(if kind == String { original } else { text }, kind)
    }))
}

#[derive(Default)]
struct Events(Vec<Event>);

impl MarkedEventReceiver for Events {
    fn on_event(&mut self, event: Event, _: Marker) {
        self.0.push(event);
    }
}

fn node(
    events: &mut std::iter::Peekable<std::vec::IntoIter<Event>>,
    anchors: &mut HashMap<usize, Value>,
    depth: usize,
) -> Result<Value> {
    if depth > 256 {
        return error("YAML nesting exceeds 256 levels");
    }
    let (value, anchor) = match events.next() {
        Some(Event::Scalar(text, style, anchor, tag)) => (scalar(text, style, tag)?, anchor),
        Some(Event::SequenceStart(anchor, tag)) => {
            check_tag(tag, "seq")?;
            let mut list = Vec::new();
            while !matches!(events.peek(), Some(Event::SequenceEnd)) {
                list.push(node(events, anchors, depth + 1)?);
            }
            events.next();
            (Value::List(list), anchor)
        }
        Some(Event::MappingStart(anchor, tag)) => {
            check_tag(tag, "map")?;
            let mut map = Vec::new();
            while !matches!(events.peek(), Some(Event::MappingEnd)) {
                let key = node(events, anchors, depth + 1)?;
                let key = key.text("YAML mapping key")?.to_owned();
                if get(&map, &key).is_some() {
                    return error(format!("duplicate YAML key {key:?}"));
                }
                map.push((key, node(events, anchors, depth + 1)?));
            }
            events.next();
            (Value::Map(map), anchor)
        }
        Some(Event::Alias(anchor)) => {
            return anchors
                .get(&anchor)
                .cloned()
                .ok_or_else(|| "recursive YAML alias".into());
        }
        _ => return error("expected a YAML value"),
    };
    if anchor != 0 {
        anchors.insert(anchor, value.clone());
    }
    Ok(value)
}

fn check_tag(tag: Option<yaml_rust2::parser::Tag>, expected: &str) -> Result<()> {
    if let Some(tag) = tag
        && !((matches!(tag.handle.as_str(), "!!" | "tag:yaml.org,2002:") && tag.suffix == expected)
            || (tag.handle == "!" && tag.suffix.is_empty()))
    {
        return error("unsupported YAML collection tag");
    }
    Ok(())
}

pub fn parse(input: &str) -> Result<Value> {
    let mut events = Events::default();
    Parser::new_from_str(input)
        .load(&mut events, true)
        .map_err(|error| error.to_string())?;
    let mut events = events.0.into_iter().peekable();
    events.next();
    if matches!(events.next(), Some(Event::DocumentStart)) {
        let root = node(&mut events, &mut HashMap::new(), 0)?;
        if matches!(events.next(), Some(Event::DocumentEnd))
            && matches!(events.next(), Some(Event::StreamEnd))
        {
            return Ok(root);
        }
    }
    error("expected exactly one YAML document")
}
