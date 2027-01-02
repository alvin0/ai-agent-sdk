use super::{ExtraFields, Message, present};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtocolRequest {
    pub options: GenerateOptions,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<Value>,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateOptions {
    pub model: String,
    pub messages: Vec<Message>,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub system: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ToolDefinition>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_format: Option<OutputFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<ReasoningEffort>,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ToolDefinition {
    pub name: String,
    #[serde(flatten)]
    pub fields: ExtraFields,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum ToolChoice {
    Mode(String),
    Named(ToolDefinition),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct OutputFormat {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(flatten)]
    pub fields: ExtraFields,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(transparent)]
pub struct ReasoningEffort(pub Value);

impl ProtocolRequest {
    /// Begin an offline request without catalog metadata or an explicit output budget.
    pub fn new(options: GenerateOptions) -> Self {
        Self {
            options,
            max_tokens: None,
            extra: ExtraFields::new(),
        }
    }

    /// Set the output token budget. The protocol's default applies when omitted.
    pub fn with_max_tokens(mut self, limit: u32) -> Self {
        self.max_tokens = Some(Value::from(limit));
        self
    }
}
