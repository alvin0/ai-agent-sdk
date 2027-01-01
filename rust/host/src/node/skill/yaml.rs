//! Decode a single bounded metadata document. No alias expansion and no intermediate YAML tree.
use super::{HostError, Value};
use crate::core::node::skill_fs::yaml_budget::YamlBudget;
use serde_json::{Map, json};
use yaml_rust2::{
    parser::{Event, EventReceiver, Parser, Tag},
    scanner::TScalarStyle,
};

enum Container {
    Sequence(Vec<Value>),
    Mapping(Map<String, Value>, Option<String>),
}

struct Document<'a> {
    path: &'a str,
    stack: Vec<Container>,
    root: Option<Value>,
    budget: YamlBudget,
    failure: Option<HostError>,
}

fn invalid(path: &str, text: &str) -> HostError {
    HostError::Callback(json!({"message":YamlBudget::syntax(path, text)}))
}

fn scalar(text: String, style: TScalarStyle, tag: Option<Tag>) -> Value {
    if style != TScalarStyle::Plain || tag.is_some_and(|tag| tag.suffix == "str") {
        return Value::String(text);
    }
    match text.as_str() {
        "true" | "True" | "TRUE" => Value::Bool(true),
        "false" | "False" | "FALSE" => Value::Bool(false),
        "" | "~" | "null" | "Null" | "NULL" => Value::Null,
        _ => Value::String(text),
    }
}

impl Document<'_> {
    fn charge(&mut self) -> Result<(), HostError> {
        self.budget
            .visit(self.path, self.stack.len())
            .map_err(HostError::Callback)
    }

    fn put(&mut self, value: Value) -> Result<(), HostError> {
        match self.stack.last_mut() {
            Some(Container::Sequence(values)) => values.push(value),
            Some(Container::Mapping(map, key)) => {
                let name = key.take().ok_or_else(|| invalid(self.path, "expected a scalar key"))?;
                map.insert(name, value);
            }
            None => self.root = Some(value),
        }
        Ok(())
    }

    fn token(&mut self, text: String, style: TScalarStyle, tag: Option<Tag>) -> Result<(), HostError> {
        if let Some(Container::Mapping(map, key @ None)) = self.stack.last_mut() {
            if map.contains_key(&text) {
                return Err(invalid(self.path, "duplicate mapping key"));
            }
            *key = Some(text);
            return Ok(());
        }
        self.charge()?;
        self.put(scalar(text, style, tag))
    }

    fn open(&mut self, frame: Container) -> Result<(), HostError> {
        if matches!(self.stack.last(), Some(Container::Mapping(_, None))) {
            return Err(invalid(self.path, "expected a scalar key"));
        }
        self.charge()?;
        self.stack.push(frame);
        Ok(())
    }

    fn close(&mut self) -> Result<(), HostError> {
        let value = match self.stack.pop() {
            Some(Container::Sequence(values)) => Value::Array(values),
            Some(Container::Mapping(map, None)) => Value::Object(map),
            _ => return Err(invalid(self.path, "incomplete collection")),
        };
        self.put(value)
    }

    fn accept(&mut self, event: Event) -> Result<(), HostError> {
        match event {
            Event::DocumentStart if self.root.is_some() => Err(invalid(self.path, "multiple documents")),
            Event::Alias(_) => Err(HostError::Callback(json!({"message":YamlBudget::aliases(self.path)}))),
            Event::Scalar(text, style, _, tag) => self.token(text, style, tag),
            Event::SequenceStart(..) => self.open(Container::Sequence(Vec::new())),
            Event::MappingStart(..) => self.open(Container::Mapping(Map::new(), None)),
            Event::SequenceEnd | Event::MappingEnd => self.close(),
            _ => Ok(()),
        }
    }
}

impl EventReceiver for Document<'_> {
    fn on_event(&mut self, event: Event) {
        self.failure = self.accept(event).err();
    }
}

pub(super) fn decode(path: &str, text: &str) -> Result<Value, HostError> {
    let mut parser = Parser::new_from_str(text);
    let mut doc = Document {
        path,
        stack: Vec::new(),
        root: None,
        budget: YamlBudget::default(),
        failure: None,
    };
    loop {
        let (event, _) = parser.next_token().map_err(|error| invalid(path, &error.to_string()))?;
        if event == Event::StreamEnd {
            return Ok(doc.root.unwrap_or(Value::Null));
        }
        doc.on_event(event);
        if let Some(error) = doc.failure.take() {
            return Err(error);
        }
    }
}
