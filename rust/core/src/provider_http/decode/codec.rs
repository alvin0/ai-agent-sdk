use crate::{http::SseEvent, io::Host, provider_antigravity};
use serde::Deserialize;
use serde_json::Value;

use super::{
    super::{Request, protocol},
    error,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::provider_http) struct Codec {
    pub(in crate::provider_http) id: String,
    #[serde(default)]
    options: Value,
    #[serde(skip)]
    pub(in crate::provider_http) custom: Option<protocol::Factory>,
}

pub(super) enum Translator {
    Custom(Box<dyn protocol::WireTranslator>),
    Antigravity(Box<provider_antigravity::Translator>),
    #[cfg(feature = "wire-responses")]
    Responses(Box<crate::wire::responses::Translator>),
    #[cfg(feature = "wire-openai-chat-completions")]
    Chat(Box<crate::wire::chat::Translator>),
    #[cfg(feature = "wire-anthropic-messages")]
    Anthropic(Box<crate::wire::anthropic::Translator>),
    #[cfg(feature = "wire-gemini-interactions")]
    Gemini(crate::wire::gemini::Translator),
}

#[derive(Default)]
pub(super) struct Translation {
    pub(super) chunks: Vec<Value>,
    pub(super) terminal: bool,
    pub(super) error: Option<Value>,
}

impl Codec {
    /// Select a built-in translator for a portable call.
    pub(in crate::provider_http) fn new(id: String, options: Value) -> Self {
        Self {
            id,
            options,
            custom: None,
        }
    }

    /// Per-call schema and tool data must not extend their lifetime to that of the adapter.
    #[cfg(feature = "js-glue")]
    pub(in crate::provider_http) fn reusable(&self) -> bool {
        self.options.get("outputFormat").is_none()
            && self
                .options
                .get("tools")
                .is_none_or(|tools| tools.as_array().is_some_and(Vec::is_empty))
    }

    pub(super) fn translator(&self, request: &Request) -> Result<Translator, Value> {
        if let Some(create) = &self.custom {
            return Ok(Translator::Custom(create()));
        }
        let _ = &self.options;
        let name = &request.display_name;
        match self.id.as_str() {
            "antigravity" => Ok(Translator::Antigravity(Box::default())),
            #[cfg(feature = "wire-responses")]
            crate::protocol_ids::OPENAI_RESPONSES => {
                let format = self
                    .options
                    .get("outputFormat")
                    .and_then(|value| serde_json::from_value(value.clone()).ok());
                let tools: Option<Vec<_>> = self
                    .options
                    .get("tools")
                    .and_then(|value| serde_json::from_value(value.clone()).ok());
                Ok(Translator::Responses(Box::new(
                    crate::wire::responses::Translator::with_controls(name, format.as_ref(), tools.as_deref()),
                )))
            }
            #[cfg(feature = "wire-openai-chat-completions")]
            crate::protocol_ids::OPENAI_CHAT_COMPLETIONS => {
                Ok(Translator::Chat(Box::new(crate::wire::chat::Translator::new(
                    name,
                    crate::wire::chat::StreamOptions {
                        json_output: Some(self.json_output()),
                        think_tags: self.options.get("thinkTags").and_then(Value::as_bool),
                        model: Some(request.model.clone()),
                    },
                ))))
            }
            #[cfg(feature = "wire-anthropic-messages")]
            crate::protocol_ids::ANTHROPIC_MESSAGES => Ok(Translator::Anthropic(Box::new(
                crate::wire::anthropic::Translator::with_json_output(name, self.json_output()),
            ))),
            #[cfg(feature = "wire-gemini-interactions")]
            crate::protocol_ids::GEMINI_INTERACTIONS => {
                Ok(Translator::Gemini(crate::wire::gemini::Translator::new(name)))
            }
            _ => Err(error(
                "INVALID_REQUEST",
                format!("{name} protocol codec {} is unavailable", self.id),
            )),
        }
    }

    #[cfg(any(feature = "wire-openai-chat-completions", feature = "wire-anthropic-messages"))]
    fn json_output(&self) -> bool {
        self.options.pointer("/outputFormat/type").and_then(Value::as_str) == Some("json_schema")
    }
}

impl Translator {
    pub(super) fn requires_individual_events(&self) -> bool {
        matches!(self, Self::Antigravity(_) | Self::Custom(_))
    }

    pub(super) fn push(&mut self, host: &impl Host, frame: SseEvent) -> Translation {
        match *self {
            Self::Custom(ref mut decoder) => match decoder.push(frame) {
                Ok(rows) => Translation {
                    terminal: rows.iter().any(|row| row.kind() == "finish"),
                    chunks: protocol::chunks(rows),
                    error: None,
                },
                Err(e) => Translation {
                    error: Some(protocol::failure(e)),
                    ..Translation::default()
                },
            },
            Self::Antigravity(ref mut translator) => {
                let mut chunks = Vec::new();
                let error = translator
                    .event(&frame.data, host, &mut chunks)
                    .err()
                    .map(|error| error.task_value());
                Translation {
                    chunks,
                    error,
                    terminal: false,
                }
            }
            #[cfg(feature = "wire-responses")]
            Self::Responses(ref mut translator) => {
                let syntax = frame.data.clone();
                let result = translator.push(frame);
                translated(result, translator.is_terminal(), syntax)
            }
            #[cfg(feature = "wire-openai-chat-completions")]
            Self::Chat(ref mut translator) => {
                let result = translator.push(frame);
                Translation {
                    chunks: result.chunks,
                    terminal: false,
                    error: result.error.map(|error| wire_error(error, result.syntax_input)),
                }
            }
            #[cfg(feature = "wire-anthropic-messages")]
            Self::Anthropic(ref mut translator) => {
                let syntax = frame.data.clone();
                let result = translator.push(frame);
                translated(result, translator.is_terminal(), syntax)
            }
            #[cfg(feature = "wire-gemini-interactions")]
            Self::Gemini(ref mut translator) => {
                let syntax = frame.data.clone();
                let result = translator.push(frame);
                translated(result, translator.is_terminal(), syntax)
            }
        }
    }

    pub(super) fn finish(&mut self) -> Result<Vec<Value>, Value> {
        match *self {
            Self::Custom(ref mut decoder) => decoder.finish().map(protocol::chunks).map_err(protocol::failure),
            Self::Antigravity(ref mut translator) => {
                let mut chunks = Vec::new();
                translator.finish(&mut chunks).map_err(|error| error.task_value())?;
                Ok(chunks)
            }
            #[cfg(feature = "wire-responses")]
            Self::Responses(ref mut translator) => translator.finish().map_err(|error| wire_error(error, None)),
            #[cfg(feature = "wire-openai-chat-completions")]
            Self::Chat(ref mut translator) => translator
                .finish()
                .map(chat_chunks)
                .map_err(|error| wire_error(error, None)),
            #[cfg(feature = "wire-anthropic-messages")]
            Self::Anthropic(ref mut translator) => translator.finish().map_err(|error| wire_error(error, None)),
            #[cfg(feature = "wire-gemini-interactions")]
            Self::Gemini(ref mut translator) => translator.finish().map_err(|error| wire_error(error, None)),
        }
    }
}

#[cfg(feature = "wire-openai-chat-completions")]
fn chat_chunks(result: crate::wire::chat::Completion) -> Vec<Value> {
    let mut chunks = result.chunks;
    if result.nan_input_tokens {
        for usage in chunks.iter_mut().filter_map(|chunk| {
            (chunk.get("type").and_then(Value::as_str) == Some("usage"))
                .then(|| chunk.get_mut("usage"))
                .flatten()
        }) {
            crate::provider_http::put(usage, "inputTokens", Value::Null);
        }
    }
    chunks
}

#[cfg(any(
    feature = "wire-responses",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
fn translated(result: Result<Vec<Value>, crate::model::WireError>, terminal: bool, syntax: String) -> Translation {
    match result {
        Ok(chunks) => Translation {
            chunks,
            terminal,
            error: None,
        },
        Err(error) => Translation {
            error: Some(wire_error(error, Some(syntax))),
            ..Translation::default()
        },
    }
}

#[cfg(any(
    feature = "wire-responses",
    feature = "wire-openai-chat-completions",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
fn wire_error(error: crate::model::WireError, syntax: Option<String>) -> Value {
    let mut value = serde_json::json!(error);
    crate::provider_http::put(&mut value, "providerHttpError", serde_json::json!(true));
    if error.cause.is_some_and(|cause| cause.name == "SyntaxError")
        && let Some(syntax) = syntax
    {
        crate::provider_http::put(&mut value, "syntaxInput", serde_json::json!(syntax));
    }
    value
}
