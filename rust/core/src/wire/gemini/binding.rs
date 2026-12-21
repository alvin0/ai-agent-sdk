use super::request::{SerializationFailure, serialize_with_diagnostics};
use super::{ENDPOINT_PATH, Translator, default_dialect, stringify};
use crate::http::SseEvent;
use crate::wire::codec::{body_envelope, encode, parse_input};
use serde_json::{Value, json};

const PROTOCOL_NAME: &str = "Gemini Interactions";

pub fn metadata_json() -> String {
    json!({ "defaultDialect": default_dialect(), "endpointPath": ENDPOINT_PATH }).to_string()
}

pub fn serialize_json(request: &str, dialect: &str) -> String {
    let result = (|| {
        serialize_with_diagnostics(
            &parse_input(request, PROTOCOL_NAME)?,
            &parse_input(dialect, PROTOCOL_NAME)?,
        )
    })();
    match result {
        Err(SerializationFailure {
            error,
            syntax_input: Some(input),
        }) => {
            // Recreate the SyntaxError using the host engine's own diagnostic.
            stringify(&json!({ "error": error, "syntaxInput": input }))
        }
        Ok(body) => body_envelope(&body),
        Err(failure) => encode(Err(failure.error)),
    }
}

pub struct BindingTranslator {
    inner: Translator,
}

impl BindingTranslator {
    pub fn new(display_name: String, _options: Option<&str>) -> Self {
        Self {
            inner: Translator::new(display_name),
        }
    }

    pub fn push(&mut self, event: Option<String>, data: String) -> String {
        let chunks = self.inner.push(SseEvent { event, data });
        encode(chunks.map(|chunks| json!({ "chunks": chunks, "terminal": self.inner.is_terminal() })))
    }

    pub fn finish(&mut self) -> String {
        encode(self.inner.finish().map(Value::Array))
    }
}
