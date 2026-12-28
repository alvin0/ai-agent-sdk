use super::{
    Captured, Fields, Name, Ordered,
    message::{Blocks, Content, Positions},
    required,
};
use crate::run_engine::protocol::{ToolFailure, ToolResult};
use serde::{
    Deserialize, Serializer,
    de::{Error, MapAccess},
    ser::SerializeMap,
};

#[derive(Default, Eq, PartialEq, Hash)]
pub(super) enum FailureOrder {
    #[default]
    Code,
    Message,
    Alias(&'static str, String),
}

impl Fields for ToolFailure {
    type Keys = FailureOrder;
    fn read<'de, A: MapAccess<'de>>(mut map: A) -> Result<Captured<Self>, A::Error> {
        let mut extra = crate::model::ExtraFields::new();
        let mut code = None;
        let mut message = None;
        let mut keys = FailureOrder::default();
        while let Some(Name(key)) = map.next_key()? {
            match key.as_ref() {
                "code" if code.is_some() => return Err(A::Error::duplicate_field("code")),
                "message" if message.is_some() => return Err(A::Error::duplicate_field("message")),
                "code" => code = Some(map.next_value()?),
                "message" if code.is_none() => {
                    keys = FailureOrder::Message;
                    message = Some(map.next_value()?);
                }
                "message" => message = Some(map.next_value()?),
                "missing" | "decode" | "parse" if code.is_none() && message.is_none() => {
                    return alias(&mut map, key.as_ref(), false);
                }
                _ => {
                    extra.insert(key.into_owned(), map.next_value()?);
                }
            }
        }
        Ok(Captured {
            value: Self {
                extra: (!extra.is_empty()).then(|| Box::new(extra)),
                code: required(code, "code")?,
                message: required(message, "message")?,
            },
            keys,
        })
    }

    fn write<S: Serializer>(&self, keys: &FailureOrder, out: S) -> Result<S::Ok, S::Error> {
        let mut map = out.serialize_map(None)?;
        match keys {
            FailureOrder::Code => {
                map.serialize_entry("code", &self.code)?;
                map.serialize_entry("message", &self.message)?;
            }
            FailureOrder::Message => {
                map.serialize_entry("message", &self.message)?;
                map.serialize_entry("code", &self.code)?;
            }
            FailureOrder::Alias(key, text) => map.serialize_entry(key, text)?,
        }
        for (key, value) in self.extra.as_deref().into_iter().flatten() {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

#[derive(Deserialize, Eq, PartialEq, Hash)]
#[serde(field_identifier, rename_all = "camelCase")]
enum Field {
    IsError,
    Error,
    Meta,
    Content,
    Value,
    AdditionalContext,
    ConcludesTurn,
    Extra(String),
}

#[derive(Default, Eq, PartialEq, Hash)]
pub(super) struct Layout {
    fields: Vec<Field>,
    content: Positions,
    additional: Positions,
    error: FailureOrder,
}

impl Fields for ToolResult {
    type Keys = Layout;
    fn read<'de, A: MapAccess<'de>>(mut map: A) -> Result<Captured<Self>, A::Error> {
        let mut keys = Layout::default();
        let (mut is_error, mut error, mut meta, mut content, mut value, mut concludes_turn) =
            (None, None, None, None, None, None);
        let mut additional_context = Vec::new();
        let mut extra = crate::model::ExtraFields::new();
        while let Some(field) = map.next_key::<Field>()? {
            super::unique(keys.fields.contains(&field))?;
            match &field {
                Field::Extra(key) => {
                    extra.insert(key.clone(), map.next_value()?);
                }
                Field::IsError => is_error = Some(map.next_value()?),
                Field::Error => {
                    let item: Option<Captured<ToolFailure>> = map.next_value()?;
                    error = Captured::optional(item, &mut keys.error);
                }
                Field::Meta => meta = map.next_value()?,
                Field::Value => value = Some(map.next_value()?),
                Field::Content => {
                    let Blocks(items, positions) = map.next_value()?;
                    content = Some(items);
                    keys.content = positions;
                }
                Field::AdditionalContext => {
                    let Blocks(items, positions) = map.next_value()?;
                    additional_context = items;
                    keys.additional = positions;
                }
                Field::ConcludesTurn => concludes_turn = map.next_value()?,
            }
            keys.fields.push(field);
        }
        let value = Self {
            invalid: None,
            undefined_fields: None,
            extra: (!extra.is_empty()).then(|| Box::new(extra)),
            is_error: required(is_error, "isError")?,
            error,
            meta,
            content: required(content, "content")?,
            value,
            additional_context,
            concludes_turn,
        };
        Ok(Captured { value, keys })
    }

    fn write<S: Serializer>(&self, keys: &Layout, out: S) -> Result<S::Ok, S::Error> {
        let mut map = out.serialize_map(Some(keys.fields.len()))?;
        for field in &keys.fields {
            match field {
                Field::Extra(_) => continue,
                Field::IsError => map.serialize_entry("isError", &self.is_error)?,
                Field::Error => map.serialize_entry("error", &self.error.as_ref().map(|e| Ordered(e, &keys.error)))?,
                Field::Meta => map.serialize_entry("meta", &self.meta)?,
                Field::Value => map.serialize_entry("value", &self.value)?,
                Field::Content => map.serialize_entry("content", &Content(&self.content, &keys.content))?,
                Field::AdditionalContext => map.serialize_entry(
                    "additionalContext",
                    &Content(&self.additional_context, &keys.additional),
                )?,
                Field::ConcludesTurn => map.serialize_entry("concludesTurn", &self.concludes_turn)?,
            }
        }
        for (key, value) in self.extra.as_deref().into_iter().flatten() {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

fn alias<'de, A: MapAccess<'de>>(map: &mut A, name: &str, conflict: bool) -> Result<Captured<ToolFailure>, A::Error> {
    use crate::run_engine::protocol::host::Failure;
    let text: String = map.next_value()?;
    let (key, failure) = match name {
        "missing" => ("missing", Failure::Missing { missing: text.clone() }),
        "decode" => ("decode", Failure::Decode { decode: text.clone() }),
        "parse" => ("parse", Failure::Parse { parse: text.clone() }),
        _ => return Err(A::Error::custom("unexpected tool failure field")),
    };
    if conflict || map.next_key::<Name>()?.is_some() {
        return Err(A::Error::custom("multiple tool failures"));
    }
    Ok(Captured {
        value: failure.into(),
        keys: FailureOrder::Alias(key, text),
    })
}
