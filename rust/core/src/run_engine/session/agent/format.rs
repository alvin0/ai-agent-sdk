//! Definition-time schema admission and typed final answers.
use super::{Error, Response};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::sync::Arc;

/// Visible output for a request. Omitted by default, leaving the format to the provider.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum OutputFormat {
    /// Plain text, including the process phase of a structured run.
    Text,
    /// JSON conforming to a provider-supported schema.
    JsonSchema {
        /// One to 64 ASCII letters, digits, underscores or hyphens.
        name: String,
        /// A bounded JSON Schema object, shared across invocations.
        schema: Arc<Value>,
    },
}

impl OutputFormat {
    /// Format tag used in model requests.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::JsonSchema { .. } => "json_schema",
        }
    }
    /// Request a named JSON Schema. The agent or invocation checks the name and schema before use.
    pub fn json_schema(name: impl Into<String>, schema: Value) -> Self {
        Self::JsonSchema {
            name: name.into(),
            schema: Arc::new(schema),
        }
    }

    pub(super) fn validate(&self) -> Result<(), Error> {
        if let Self::JsonSchema { name, schema } = self {
            crate::agent_definition::definition::output_name(name).map_err(Error::config)?;
            crate::tool::definition::validate_schema(schema).map_err(Error::config)?;
        }
        Ok(())
    }

    pub(super) fn structured(&self) -> bool {
        matches!(self, Self::JsonSchema { .. })
    }

    #[cfg(any(
        feature = "wire-responses",
        feature = "wire-openai-chat-completions",
        feature = "wire-anthropic-messages",
        feature = "wire-gemini-interactions"
    ))]
    pub(crate) fn wire(&self) -> crate::model::OutputFormat {
        let fields = match self {
            Self::Text => Default::default(),
            Self::JsonSchema { name, schema } => {
                let parts = [
                    ("name".into(), Value::String(name.clone())),
                    ("schema".into(), schema.as_ref().clone()),
                ];
                parts.into_iter().collect()
            }
        };
        crate::model::OutputFormat {
            kind: self.kind().into(),
            fields,
        }
    }
}

impl Response {
    /// Decode the final answer into the caller's type. Text answers must also be valid JSON to decode.
    pub fn output<T: DeserializeOwned>(&self) -> Result<T, serde_json::Error> {
        serde_json::from_str(&self.text)
    }
}
