use std::collections::HashMap;
use std::iter::Peekable;
use yaml_rust2::{
    parser::{Event, EventReceiver, Parser},
    scanner::TScalarStyle,
};

use crate::{Result, error};

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Value {
    #[default]
    Null,
    String(String),
    Number(String, &'static str),
    Boolean(bool),
    Sequence(Vec<Value>),
    Mapping(Vec<(String, Value)>),
}

impl Value {
    pub fn string(&self) -> Result<&str> {
        match self {
            Self::String(value) => Ok(value),
            _ => error("expected a string"),
        }
    }

    pub fn sequence(&self) -> Result<&[Self]> {
        match self {
            Self::Sequence(values) => Ok(values),
            _ => error("expected a sequence"),
        }
    }

    pub fn items(&self) -> &[Self] {
        match self {
            Self::Sequence(values) => values,
            _ => std::slice::from_ref(self),
        }
    }

    pub fn mapping(&self) -> Result<&[(String, Self)]> {
        match self {
            Self::Mapping(values) => Ok(values),
            _ => error("expected a mapping"),
        }
    }

    pub fn get(&self, key: &str) -> Option<&Self> {
        self.mapping()
            .ok()?
            .iter()
            .rev()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    pub fn required(&self, key: &str) -> Result<&Self> {
        self.get(key)
            .ok_or_else(|| format!("missing required key {key}"))
    }

    pub fn optional_string(&self, key: &str) -> Result<Option<&str>> {
        self.get(key).map(Self::string).transpose()
    }
}

pub fn map(entries: &[(&str, Value)]) -> Value {
    Value::Mapping(
        entries
            .iter()
            .map(|(key, value)| ((*key).into(), value.clone()))
            .collect(),
    )
}

pub fn string(value: &str) -> Value {
    Value::String(value.into())
}

#[derive(Default)]
struct Events(Vec<Event>);

impl EventReceiver for Events {
    fn on_event(&mut self, event: Event) {
        self.0.push(event);
    }
}

pub fn parse(input: &str) -> Result<Value> {
    let mut events = Events::default();
    Parser::new_from_str(input)
        .load(&mut events, true)
        .map_err(|e| e.to_string())?;
    let mut events = events.0.into_iter().peekable();
    if events.next() != Some(Event::StreamStart) || events.next() != Some(Event::DocumentStart) {
        return error("expected one YAML document");
    }
    let value = read(&mut events, &mut HashMap::new(), 0)?;
    if events.next() != Some(Event::DocumentEnd) || events.next() != Some(Event::StreamEnd) {
        return error("expected one YAML document");
    }
    Ok(value)
}

fn read(
    events: &mut Peekable<impl Iterator<Item = Event>>,
    anchors: &mut HashMap<usize, Value>,
    depth: usize,
) -> Result<Value> {
    if depth > 128 {
        return error("YAML nesting exceeds 128 levels");
    }
    let (value, anchor) = match events.next() {
        Some(Event::Alias(id)) => {
            return anchors
                .get(&id)
                .cloned()
                .ok_or_else(|| "recursive or unresolved YAML alias".into());
        }
        Some(Event::Scalar(text, style, anchor, tag)) => {
            let tag = tag
                .as_ref()
                .map(|tag| (tag.handle.as_str(), tag.suffix.as_str()));
            let value = match tag {
                None | Some(("!", "")) if style != TScalarStyle::Plain || tag.is_some() => {
                    Value::String(text)
                }
                None => scalar(text),
                Some(("tag:yaml.org,2002:", "str")) => Value::String(text),
                Some(("tag:yaml.org,2002:", kind)) => {
                    let parsed = scalar(text.clone());
                    match (kind, &parsed) {
                        ("null", Value::Null)
                        | ("bool", Value::Boolean(_))
                        | ("int", Value::Number(_, "integer"))
                        | ("float", Value::Number(_, "double")) => parsed,
                        ("float", Value::Number(_, "integer")) => Value::Number(text, "double"),
                        _ => return error("invalid explicitly tagged YAML scalar"),
                    }
                }
                _ => return error("unsupported YAML tag"),
            };
            (value, anchor)
        }
        Some(Event::SequenceStart(anchor, tag)) => {
            if tag.is_some_and(|tag| tag.suffix != "seq" && !tag.suffix.is_empty()) {
                return error("unsupported YAML sequence tag");
            }
            let mut values = Vec::new();
            while events.peek() != Some(&Event::SequenceEnd) {
                values.push(read(events, anchors, depth + 1)?);
            }
            events.next();
            (Value::Sequence(values), anchor)
        }
        Some(Event::MappingStart(anchor, tag)) => {
            if tag.is_some_and(|tag| tag.suffix != "map" && !tag.suffix.is_empty()) {
                return error("unsupported YAML mapping tag");
            }
            let mut values = Vec::new();
            while events.peek() != Some(&Event::MappingEnd) {
                let key = read(events, anchors, depth + 1)?.string()?.to_owned();
                if values.iter().any(|(name, _)| name == &key) {
                    return error(format!("duplicate YAML key {key}"));
                }
                values.push((key, read(events, anchors, depth + 1)?));
            }
            events.next();
            (Value::Mapping(values), anchor)
        }
        _ => return error("unexpected YAML event"),
    };
    if anchor != 0 {
        anchors.insert(anchor, value.clone());
    }
    Ok(value)
}

fn scalar(value: String) -> Value {
    match value.as_str() {
        "" | "~" | "null" | "Null" | "NULL" => return Value::Null,
        "true" | "True" | "TRUE" => return Value::Boolean(true),
        "false" | "False" | "FALSE" => return Value::Boolean(false),
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => {
            return Value::Number("INF".into(), "double");
        }
        "-.inf" | "-.Inf" | "-.INF" => return Value::Number("-INF".into(), "double"),
        ".nan" | ".NaN" | ".NAN" => return Value::Number("NaN".into(), "double"),
        _ => {}
    }
    fn digits(value: &str, radix: u32) -> bool {
        !value.is_empty() && value.chars().all(|ch| ch.is_digit(radix))
    }
    let unsigned = value.strip_prefix(['+', '-']).unwrap_or(&value);
    if digits(unsigned, 10)
        || value
            .strip_prefix("0x")
            .is_some_and(|text| digits(text, 16))
        || value.strip_prefix("0o").is_some_and(|text| digits(text, 8))
    {
        return Value::Number(value, "integer");
    }
    if unsigned.bytes().any(|byte| byte.is_ascii_digit())
        && unsigned
            .bytes()
            .all(|byte| byte.is_ascii_digit() || b".eE+-".contains(&byte))
        && value.parse::<f64>().is_ok()
    {
        return Value::Number(value, "double");
    }
    Value::String(value)
}
