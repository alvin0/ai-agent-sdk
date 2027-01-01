//! Decode service replies. Keep the normal serde path. If a field outside
//! the schema cannot be represented, validate its complete JSON token but
//! do not construct its tree. Descent follows only finite envelope edges.
use serde::de::{Deserializer, MapAccess, Visitor};
use serde_json::{Map, Result, Value, value::RawValue};
use std::fmt;

/// Schema of a reply or a nested record, independent of the HTTP transport.
#[derive(Clone, Copy)]
pub(crate) enum Reply {
    Grant,
    Claims,
    Catalog,
    Cloud,
    Event,
    Embedding,
    Envelope,
    Received,
    #[cfg(feature = "decision")]
    Decision,
    Detail,
    Account,
    Model,
    Capabilities,
    Operation,
    Payload,
    Candidate,
    Content,
    Part,
    Vector,
    Usage,
    #[cfg(feature = "decision")]
    Answer,
    Whole,
}

impl Reply {
    pub(crate) fn read(self, text: &str) -> Result<Value> {
        serde_json::from_str(text).or_else(|error| {
            if !text.trim_start().starts_with('{') || matches!(self, Self::Whole) {
                return Err(error);
            }
            let mut decoder = serde_json::Deserializer::from_str(text);
            let value = decoder.deserialize_map(self)?;
            decoder.end()?;
            Ok(value)
        })
    }

    pub(crate) fn host(self, text: &str) -> Result<Value> {
        self.read(&crate::js_json_utf16::encode(text))
    }

    fn field(self, key: &str) -> Option<Field> {
        use Field::{Dictionary, Object, Rows};
        use Reply::{
            Account, Candidate, Capabilities, Content, Detail, Model, Operation, Part, Payload, Usage, Vector,
        };
        match (self, key) {
            (Self::Grant, "error" | "endpoints") => Some(Object(Detail)),
            (Self::Claims, "https://api.openai.com/auth") => Some(Object(Account)),
            (Self::Catalog, "models" | "data") => Some(Rows(Model)),
            (Model, "capabilities") => Some(Object(Capabilities)),
            (Model, "supported_reasoning_levels") => Some(Rows(Detail)),
            (Capabilities, "limits" | "supports") => Some(Object(Detail)),
            (Self::Cloud, "models") => Some(Dictionary(Model)),
            (Self::Cloud, "response") => Some(Object(Operation)),
            (Self::Cloud | Operation, "cloudaicompanionProject") => Some(Object(Detail)),
            (Self::Cloud, "allowedTiers") => Some(Rows(Detail)),
            (Self::Event, "response") => Some(Object(Payload)),
            (Self::Event | Payload, "candidates") => Some(Rows(Candidate)),
            (Self::Event | Payload, "promptFeedback" | "usageMetadata") => Some(Object(Detail)),
            (Candidate, "content") => Some(Object(Content)),
            (Content, "parts") => Some(Rows(Part)),
            (Part, "functionCall" | "inlineData" | "inline_data") => Some(Object(Detail)),
            (Self::Envelope, "received") => Some(Object(Self::Received)),
            (Self::Received, "payload") => Some(Object(Self::Embedding)),
            (Self::Embedding, "data" | "embeddings") => Some(Rows(Vector)),
            (Self::Embedding, "embedding") => Some(Object(Vector)),
            (Self::Embedding, "usage" | "usageMetadata") => Some(Object(Usage)),
            (Vector, "statistics") | (Usage, "input_tokens_details" | "output_tokens_details") => Some(Object(Detail)),
            #[cfg(feature = "decision")]
            (Self::Decision, "usage") => Some(Object(Usage)),
            #[cfg(feature = "decision")]
            (Self::Decision, "answers") => Some(Field::Entries(Self::Answer)),
            #[cfg(feature = "decision")]
            (Self::Answer, "probabilities") => Some(Rows(Detail)),
            _ => self.keeps(key).then_some(Object(Self::Whole)),
        }
    }

    fn keeps(self, key: &str) -> bool {
        match self {
            Self::Grant => grant_field(key),
            Self::Envelope => key == "batch",
            Self::Received => key == "providerRequestId",
            Self::Claims => matches!(key, "exp" | "email"),
            Self::Account => matches!(
                key,
                "chatgpt_account_id" | "chatgpt_plan_type" | "chatgpt_account_is_fedramp"
            ),
            Self::Cloud => matches!(
                key,
                "access_token" | "refresh_token" | "expires_in" | "email" | "name" | "done"
            ),
            Self::Model => model_field(key),
            Self::Capabilities => matches!(key, "type" | "family"),
            Self::Event | Self::Payload => key == "error",
            Self::Candidate => key == "finishReason",
            Self::Part => matches!(key, "text" | "thought" | "thoughtSignature"),
            Self::Vector => matches!(key, "index" | "embedding" | "values"),
            Self::Usage => matches!(
                key,
                "prompt_tokens"
                    | "input_tokens"
                    | "output_tokens"
                    | "total_tokens"
                    | "compute_units"
                    | "promptTokenCount"
                    | "totalTokenCount"
            ),
            #[cfg(feature = "decision")]
            Self::Decision => key == "model",
            #[cfg(feature = "decision")]
            Self::Answer => matches!(
                key,
                "name" | "type" | "score" | "legend" | "confidence" | "choice" | "noul" | "probability" | "refusal"
            ),
            Self::Detail => detail(key),
            _ => false,
        }
    }
}

fn grant_field(key: &str) -> bool {
    matches!(
        key,
        "device_auth_id"
            | "device_code"
            | "user_code"
            | "userCode"
            | "verification_uri"
            | "interval"
            | "expires_in"
            | "authorization_code"
            | "code_verifier"
            | "id_token"
            | "access_token"
            | "refresh_token"
            | "account_id"
            | "scope"
            | "token_type"
            | "login"
            | "name"
            | "id"
            | "token"
            | "expires_at"
            | "refresh_in"
            | "code"
    )
}

fn model_field(key: &str) -> bool {
    matches!(
        key,
        "slug"
            | "display_name"
            | "description"
            | "input_modalities"
            | "output_modalities"
            | "context_window"
            | "max_context_window"
            | "id"
            | "name"
            | "vision"
            | "supported_endpoints"
            | "isInternal"
            | "disabled"
            | "displayName"
            | "maxTokens"
            | "maxOutputTokens"
    )
}

fn detail(key: &str) -> bool {
    matches!(
        key,
        "id" | "api"
            | "isDefault"
            | "code"
            | "effort"
            | "max_context_window_tokens"
            | "max_output_tokens"
            | "max_inputs"
            | "vision"
            | "responses"
            | "dimensions"
            | "blockReason"
            | "promptTokenCount"
            | "candidatesTokenCount"
            | "cachedContentTokenCount"
            | "thoughtsTokenCount"
            | "totalTokenCount"
            | "name"
            | "args"
            | "data"
            | "mimeType"
            | "mime_type"
            | "cached_tokens"
            | "cache_write_tokens"
            | "reasoning_tokens"
            | "probability"
            | "label"
            | "value"
            | "truncated"
            | "token_count"
    )
}

enum Field {
    Object(Reply),
    Rows(Reply),
    Dictionary(Reply),
    #[cfg(feature = "decision")]
    Entries(Reply),
}

impl Field {
    fn read(self, raw: &RawValue) -> Result<Value> {
        let text = raw.get();
        match self {
            Self::Object(shape) => shape.read(text),
            Self::Rows(shape) if text.starts_with('[') => rows(text, shape),
            Self::Dictionary(shape) if text.starts_with('{') => dictionary(text, shape),
            #[cfg(feature = "decision")]
            Self::Entries(shape) if text.starts_with('{') => dictionary(text, shape),
            #[cfg(feature = "decision")]
            Self::Entries(shape) if text.starts_with('[') => rows(text, shape),
            _ => serde_json::from_str(text),
        }
    }
}

fn rows(text: &str, shape: Reply) -> Result<Value> {
    let items: Vec<&RawValue> = serde_json::from_str(text)?;
    items
        .into_iter()
        .map(|item| shape.read(item.get()))
        .collect::<Result<Vec<_>>>()
        .map(Value::Array)
}

fn dictionary(text: &str, shape: Reply) -> Result<Value> {
    serde_json::Deserializer::from_str(text).deserialize_map(Directory(shape))
}

struct Directory(Reply);

impl<'de> Visitor<'de> for Directory {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("named entries")
    }
    fn visit_map<A: MapAccess<'de>>(self, fields: A) -> std::result::Result<Value, A::Error> {
        project(fields, |_| Some(Field::Object(self.0)))
    }
}

impl<'de> Visitor<'de> for Reply {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a service response")
    }
    fn visit_map<A: MapAccess<'de>>(self, fields: A) -> std::result::Result<Value, A::Error> {
        project(fields, |key| self.field(key))
    }
}

fn project<'de, A: MapAccess<'de>>(
    mut fields: A,
    choose: impl Fn(&str) -> Option<Field>,
) -> std::result::Result<Value, A::Error> {
    let mut object = Map::new();
    while let Some((key, raw)) = fields.next_entry::<String, &RawValue>()? {
        if let Some(field) = choose(&key) {
            let value = field.read(raw).map_err(serde::de::Error::custom)?;
            object.insert(key, value);
        }
    }
    Ok(Value::Object(object))
}

pub(crate) fn depth(e: &serde_json::Error) -> bool {
    e.to_string().starts_with("recursion limit exceeded")
}

// The portable JSON transport has a fixed embedding decoder. A custom
// callback can inspect every field. Deliver the validated text intact
// when an extension is too deep to transfer as a Rust JSON tree.
pub(crate) fn response_body(text: &str, portable: bool) -> Result<(&'static str, Value)> {
    if portable {
        return Ok(("body", Reply::Embedding.host(text)?));
    }
    match crate::js_json_utf16::from_host(text) {
        Ok(body) => Ok(("body", body)),
        Err(error) if !depth(&error) => Err(error),
        Err(error) => {
            let _: &serde_json::value::RawValue = serde_json::from_str(text).map_err(|_| error)?;
            Ok(("bodyText", Value::String(text.to_owned())))
        }
    }
}
