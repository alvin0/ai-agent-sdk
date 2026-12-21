use serde_json::{Value, json};

use super::{Fault, View};
use crate::model::{ContentBlock, Message};

type Host<'a> = dyn Fn(&str, Value) -> Result<Value, Fault> + 'a;

#[derive(Clone)]
pub(super) enum Node<'a> {
    Message(&'a Message),
    Blocks(&'a [ContentBlock]),
    Block(&'a ContentBlock),
    Text(&'a str),
    Borrowed(Option<&'a View<'a>>),
    Inline(Option<&'a Value>),
    Live(Value, &'a Host<'a>),
}

impl<'a> Node<'a> {
    pub(super) fn live(host: &'a Host<'a>) -> Result<Self, Fault> {
        Self::read(host, "root", Value::Null)
    }

    fn read(host: &'a Host<'a>, operation: &str, input: Value) -> Result<Self, Fault> {
        Ok(Self::Live(host(operation, input)?, host))
    }

    pub(super) fn field(&self, name: &str) -> Result<Self, Fault> {
        match self {
            Self::Message(message) => Ok(match name {
                "role" => Self::Text(&message.role),
                "content" => Self::Blocks(&message.content),
                _ => Self::Inline(message.extra.get(name)),
            }),
            Self::Block(block) => Ok(match name {
                "type" => Self::Text(&block.kind),
                _ => Self::Inline(block.fields.get(name)),
            }),
            Self::Blocks(_) | Self::Text(_) => Ok(Self::Inline(None)),
            Self::Inline(value) => Ok(Self::Inline(value.and_then(|value| value.get(name)))),
            Self::Borrowed(value) => Ok(Self::Borrowed(value.and_then(|v| v.get(name)))),
            Self::Live(value, host) => Self::read(*host, "field", json!([value.get(1), name])),
        }
    }

    pub(super) fn item(&self, index: usize) -> Result<Self, Fault> {
        match self {
            Self::Blocks(blocks) => Ok(blocks.get(index).map_or(Self::Inline(None), Self::Block)),
            Self::Message(_) | Self::Block(_) | Self::Text(_) => Ok(Self::Inline(None)),
            Self::Inline(value) => Ok(Self::Inline(value.and_then(|value| value.get(index)))),
            Self::Borrowed(value) => Ok(Self::Borrowed(value.and_then(|v| v.array()?.get(index)))),
            Self::Live(value, host) => Self::read(*host, "item", json!([value.get(1), index])),
        }
    }

    pub(super) fn len(&self) -> Option<usize> {
        match self {
            Self::Blocks(blocks) => Some(blocks.len()),
            Self::Inline(value) => value.as_ref()?.as_array().map(Vec::len),
            Self::Borrowed(value) => Some(value.as_ref()?.array()?.len()),
            Self::Live(value, _) if self.tag() == Some("array") => {
                value.get(2)?.as_u64().and_then(|length| usize::try_from(length).ok())
            }
            _ => None,
        }
    }

    fn tag(&self) -> Option<&str> {
        match self {
            Self::Live(value, _) => value.get(0).and_then(Value::as_str),
            _ => None,
        }
    }

    pub(super) fn is_object(&self) -> bool {
        match self {
            Self::Message(_) | Self::Block(_) => true,
            Self::Blocks(_) | Self::Text(_) => false,
            Self::Inline(value) => value.is_some_and(Value::is_object),
            Self::Borrowed(value) => matches!(value, Some(View::Object(_))),
            Self::Live(..) => self.tag() == Some("object"),
        }
    }

    pub(super) fn missing(&self) -> bool {
        matches!(self, Self::Inline(None) | Self::Borrowed(None)) || self.tag() == Some("undefined")
    }

    fn scalar(&self, tag: &str) -> Option<&Value> {
        match self {
            Self::Inline(value) => *value,
            Self::Live(value, _) if self.tag() == Some(tag) => value.get(1),
            _ => None,
        }
    }

    pub(super) fn text(&self) -> Option<&str> {
        if let Self::Text(s) = self {
            return Some(s);
        }
        if let Self::Borrowed(Some(view)) = self {
            return view.text();
        }
        self.scalar("string")?.as_str()
    }

    pub(super) fn boolean(&self) -> Option<bool> {
        if let Self::Borrowed(Some(view)) = self {
            return if let View::Bool(flag) = view { Some(*flag) } else { None };
        }
        self.scalar("boolean")?.as_bool()
    }

    pub(super) fn number(&self) -> Option<f64> {
        if let Self::Borrowed(Some(view)) = self {
            return view.number();
        }
        self.scalar("number")?.as_f64()
    }

    pub(super) fn string_choice(&self, choices: &[&str]) -> Result<bool, Fault> {
        if let Some(text) = self.text() {
            return Ok(choices.contains(&text));
        }
        if let Self::Live(value, host) = self
            && matches!(self.tag(), Some("object" | "array" | "opaque"))
        {
            let string = Self::read(*host, "coerce", json!(value.get(1)))?;
            return Ok(string.text().is_some_and(|text| choices.contains(&text)));
        }
        Ok(false)
    }

    pub(super) fn identity(&self) -> Option<u64> {
        match self {
            Self::Live(value, _) if self.tag() == Some("object") => value.get(1).and_then(Value::as_u64),
            _ => None,
        }
    }

    pub(super) fn claim(&self, kind: &str, id: &str) -> Result<(), Fault> {
        if let Self::Live(_, host) = self {
            Self::read(*host, kind, json!(id))?;
        }
        Ok(())
    }
}
