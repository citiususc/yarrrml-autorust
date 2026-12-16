use std::collections::HashMap;
use yaml_rust2::{
    parser::{Event, Parser, Tag},
    scanner::{Marker, TScalarStyle},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Null,
    String(String),
    Scalar(String, &'static str),
    Seq(Vec<Value>),
    Map(Vec<(String, Value)>),
}
impl Value {
    pub fn string(&self) -> Result<&str, String> {
        match self {
            Self::String(s) => Ok(s),
            _ => Err("expected a string".into()),
        }
    }
    pub fn map(&self) -> Result<&[(String, Value)], String> {
        match self {
            Self::Map(m) => Ok(m),
            _ => Err("expected a mapping".into()),
        }
    }
    pub fn seq(&self) -> Result<&[Value], String> {
        match self {
            Self::Seq(s) => Ok(s),
            _ => Err("expected a sequence".into()),
        }
    }
    pub fn items(&self) -> &[Value] {
        match self {
            Self::Seq(s) => s,
            _ => std::slice::from_ref(self),
        }
    }
}

// Resolve YAML 1.2 Core scalars while retaining the spelling required by YARRRML.
fn scalar(s: &str) -> Value {
    let lower = s.to_ascii_lowercase();
    let core_case = s == lower
        || s == s.to_ascii_uppercase()
        || s.chars().enumerate().all(|(i, c)| {
            if i == 0 {
                !c.is_ascii_lowercase()
            } else {
                !c.is_ascii_uppercase()
            }
        });
    let text = |s: &str, kind| Value::Scalar(s.to_owned(), kind);
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let unsigned = s.strip_prefix(['+', '-']).unwrap_or(s);
    if s.is_empty() || s == "~" || (core_case && lower == "null") {
        Value::Null
    } else if core_case && matches!(lower.as_str(), "true" | "false") {
        text(&lower, "boolean")
    } else if digits(unsigned)
        || s.strip_prefix("0x")
            .is_some_and(|x| !x.is_empty() && x.bytes().all(|c| c.is_ascii_hexdigit()))
        || s.strip_prefix("0o")
            .is_some_and(|x| !x.is_empty() && x.bytes().all(|c| matches!(c, b'0'..=b'7')))
    {
        text(s, "integer")
    } else if matches!(
        s,
        ".inf"
            | ".Inf"
            | ".INF"
            | "+.inf"
            | "+.Inf"
            | "+.INF"
            | "-.inf"
            | "-.Inf"
            | "-.INF"
            | ".nan"
            | ".NaN"
            | ".NAN"
    ) {
        text(
            match lower.as_str() {
                "-.inf" => "-INF",
                ".nan" => "NaN",
                _ => "INF",
            },
            "double",
        )
    } else if (s.contains('.') || lower.contains('e')) && s.parse::<f64>().is_ok() {
        text(s, "double")
    } else {
        Value::String(s.to_owned())
    }
}

pub fn parse(input: &str) -> Result<Value, String> {
    let mut document = Document {
        parser: Parser::new_from_str(input),
        anchors: HashMap::new(),
    };
    document.expect(Event::StreamStart)?;
    if document.peek()? == &Event::StreamEnd {
        return Ok(Value::Null);
    }
    document.expect(Event::DocumentStart)?;
    let value = document.value(0)?;
    document.expect(Event::DocumentEnd)?;
    if document.peek()? != &Event::StreamEnd {
        return Err("expected exactly one YAML document".into());
    }
    Ok(value)
}

struct Document<'a> {
    parser: Parser<std::str::Chars<'a>>,
    anchors: HashMap<usize, Value>,
}

impl Document<'_> {
    fn next(&mut self) -> Result<(Event, Marker), String> {
        self.parser.next_token().map_err(|error| error.to_string())
    }

    fn peek(&mut self) -> Result<&Event, String> {
        self.parser
            .peek()
            .map(|(event, _)| event)
            .map_err(|error| error.to_string())
    }

    fn expect(&mut self, expected: Event) -> Result<(), String> {
        let (found, marker) = self.next()?;
        if expected != found {
            return Err(at(marker, "unexpected YAML event"));
        }
        Ok(())
    }

    fn value(&mut self, depth: usize) -> Result<Value, String> {
        let (event, marker) = self.next()?;
        if depth > 128 {
            return Err(at(marker, "YAML nesting exceeds 128 levels"));
        }
        let (anchor, value) = match event {
            Event::Alias(anchor) => {
                return self
                    .anchors
                    .get(&anchor)
                    .cloned()
                    .ok_or_else(|| at(marker, "recursive YAML alias"))
            }
            Event::Scalar(text, style, anchor, tag) => {
                let value = resolve_scalar(text, style, tag).map_err(|error| at(marker, &error))?;
                (anchor, value)
            }
            Event::SequenceStart(anchor, tag) => {
                validate_collection_tag(tag, "seq").map_err(|error| at(marker, &error))?;
                let mut values = Vec::new();
                while self.peek()? != &Event::SequenceEnd {
                    values.push(self.value(depth + 1)?);
                }
                self.expect(Event::SequenceEnd)?;
                (anchor, Value::Seq(values))
            }
            Event::MappingStart(anchor, tag) => {
                validate_collection_tag(tag, "map").map_err(|error| at(marker, &error))?;
                let mut values = Vec::new();
                while self.peek()? != &Event::MappingEnd {
                    let key = self.value(depth + 1)?;
                    let key = key
                        .string()
                        .map_err(|_| at(marker, "YARRRML mapping keys must be strings"))?;
                    if values.iter().any(|(existing, _)| existing == key) {
                        return Err(at(marker, &format!("duplicate YAML key {key:?}")));
                    }
                    values.push((key.to_owned(), self.value(depth + 1)?));
                }
                self.expect(Event::MappingEnd)?;
                (anchor, Value::Map(values))
            }
            _ => return Err(at(marker, "expected a YAML value")),
        };
        if anchor != 0 {
            self.anchors.insert(anchor, value.clone());
        }
        Ok(value)
    }
}

fn at(marker: Marker, error: &str) -> String {
    format!(
        "YAML line {}, column {}: {error}",
        marker.line(),
        marker.col() + 1
    )
}

const CORE: &str = "tag:yaml.org,2002:";

fn validate_collection_tag(tag: Option<Tag>, kind: &str) -> Result<(), String> {
    if let Some(tag) = tag {
        if (tag.handle != CORE || tag.suffix != kind)
            && (tag.handle != "!" || !tag.suffix.is_empty())
        {
            return Err(format!(
                "invalid YAML tag {}{} on a {kind}",
                tag.handle, tag.suffix
            ));
        }
    }
    Ok(())
}

fn resolve_scalar(text: String, style: TScalarStyle, tag: Option<Tag>) -> Result<Value, String> {
    let Some(tag) = tag else {
        return Ok(if style == TScalarStyle::Plain {
            scalar(&text)
        } else {
            Value::String(text)
        });
    };
    if (tag.handle == "!" && tag.suffix.is_empty()) || (tag.handle == CORE && tag.suffix == "str") {
        return Ok(Value::String(text));
    }
    if tag.handle == CORE {
        let core_value = scalar(&text);
        return match (tag.suffix.as_str(), core_value) {
            ("null", Value::Null) => Ok(Value::Null),
            ("bool", value @ Value::Scalar(_, "boolean"))
            | ("int", value @ Value::Scalar(_, "integer"))
            | ("float", value @ Value::Scalar(_, "double")) => Ok(value),
            ("float", Value::Scalar(_, "integer")) if text.parse::<f64>().is_ok() => {
                Ok(Value::Scalar(text, "double"))
            }
            _ => Err(format!(
                "invalid or unsupported YAML scalar tag !!{}",
                tag.suffix
            )),
        };
    }
    Err(format!(
        "unsupported YAML scalar tag {}{}",
        tag.handle, tag.suffix
    ))
}
