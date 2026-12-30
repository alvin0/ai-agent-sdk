//! Typed wire settings. Absent fields always keep the selected provider's dialect defaults.
use super::ProviderConfig;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// Level of detail requested for a Responses reasoning summary.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningSummary {
    /// Let the model choose the detail level (default).
    Auto,
    /// Short summary.
    Concise,
    /// Extended summary.
    Detailed,
}

/// Optional Responses controls. Storage and prompt cache keys come from OpenAi.
#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResponsesDialect {
    /// Permit temperature and top-p. Defaults to true.
    pub sampling: Option<bool>,
    /// Send the output budget. Defaults to true.
    pub max_output_tokens: Option<bool>,
    /// Permit schema outputs. Defaults to true.
    pub structured_outputs: Option<bool>,
    /// Extra response fields. Defaults to encrypted reasoning content.
    pub include: Option<Vec<String>>,
    /// Summary detail. Defaults to automatic.
    pub reasoning_summary: Option<ReasoningSummary>,
    /// Include phase information on messages. Off by default.
    pub message_phase: Option<bool>,
}

/// Select the output budget field. Overrides OpenAiChat's completion_tokens setting.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MaxTokensField {
    /// Use the conventional max_tokens field.
    MaxTokens,
    /// Include reasoning in max_completion_tokens.
    MaxCompletionTokens,
    /// Omit the budget.
    Disabled,
}

/// Chat response format for schema requests.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StructuredOutputs {
    /// Send the full schema (default).
    JsonSchema,
    /// Request a JSON object without sending a schema.
    JsonObject,
    /// Omit the format.
    Disabled,
}

/// Chat reasoning controls.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatReasoning {
    /// OpenAI reasoning effort.
    OpenAi,
    /// DeepSeek thinking control.
    DeepSeek,
    /// Omit the control.
    Disabled,
}

/// How to replay reasoning in earlier assistant turns.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningReplay {
    /// Pick the field from the original response (default).
    Auto,
    /// Send reasoning_content.
    ReasoningContent,
    /// Send reasoning.
    Reasoning,
    /// Do not replay reasoning.
    Disabled,
}

/// Additional Chat Completions controls. Role and usage come from OpenAiChat.
#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatCompletionsDialect {
    /// Permit temperature and top-p. Defaults to true.
    pub sampling: Option<bool>,
    /// Override or suppress the output token field.
    pub max_tokens_field: Option<MaxTokensField>,
    /// Response format. Defaults to JSON Schema.
    pub structured_outputs: Option<StructuredOutputs>,
    /// Permit tools. Defaults to true.
    pub tools: Option<bool>,
    /// Forward parallel tool calls. Defaults to false.
    pub parallel_tool_calls: Option<bool>,
    /// Permit stop sequences. Defaults to true.
    pub stop: Option<bool>,
    /// Permit seeds. Defaults to false.
    pub seed: Option<bool>,
    /// Reasoning effort format. OpenAI by default for the named adapter.
    pub reasoning_format: Option<ChatReasoning>,
    /// Reasoning replay mode. Automatic by default.
    pub reasoning_replay: Option<ReasoningReplay>,
    /// Optional cache key. Omitted by default.
    pub prompt_cache_key: Option<String>,
    /// Override the endpoint suffix. Defaults to /chat/completions.
    pub path: Option<String>,
    /// Recognize inline thinking tags. Defaults to model inference.
    pub think_tags: Option<bool>,
}

/// Effort control used with Anthropic.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AnthropicReasoningFormat {
    /// Set effort in output_config (default).
    OutputConfig,
    /// Translate the effort to a thinking token budget.
    ThinkingBudget,
}

/// Explicit Anthropic thinking override.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Thinking {
    /// Delegate the choice to the model.
    Adaptive,
    /// Disable extended thinking.
    Disabled,
}

/// Lifetime of an ephemeral prompt cache entry.
#[derive(Clone, Copy, Serialize)]
pub enum CacheTtl {
    /// Five minutes.
    #[serde(rename = "5m")]
    FiveMinutes,
    /// One hour.
    #[serde(rename = "1h")]
    OneHour,
}

/// Optional Messages controls. Version, beta and cache enablement come from Anthropic.
#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnthropicDialect {
    /// How to encode reasoning effort. Defaults to output_config.
    pub reasoning_format: Option<AnthropicReasoningFormat>,
    /// Override the protocol's default effort-to-token map.
    pub budgets: Option<BTreeMap<String, u32>>,
    /// Explicit thinking override. Defaults to effort-based selection.
    pub thinking: Option<Thinking>,
    /// Explicit lifetime for cache entries. No TTL field by default.
    pub prompt_caching_ttl: Option<CacheTtl>,
}

#[derive(Default)]
pub(super) enum Settings {
    #[default]
    Default,
    #[cfg(feature = "wire-responses")]
    Responses(ResponsesDialect),
    #[cfg(feature = "wire-openai-chat-completions")]
    Chat(ChatCompletionsDialect),
    #[cfg(feature = "wire-anthropic-messages")]
    Messages(AnthropicDialect),
}

impl ProviderConfig {
    /// Select a named OpenAI provider with additional Responses overrides.
    #[cfg(feature = "wire-responses")]
    pub fn responses(provider: super::OpenAi, dialect: ResponsesDialect) -> Self {
        Self {
            settings: Settings::Responses(dialect),
            ..Self::new(provider)
        }
    }

    /// Select an OpenAI-compatible provider with Chat Completions overrides.
    #[cfg(feature = "wire-openai-chat-completions")]
    pub fn chat(provider: super::OpenAiChat, dialect: ChatCompletionsDialect) -> Self {
        Self {
            settings: Settings::Chat(dialect),
            ..Self::new(provider)
        }
    }

    /// Select a named Anthropic provider with thinking or cache overrides.
    #[cfg(feature = "wire-anthropic-messages")]
    pub fn messages(provider: super::Anthropic, dialect: AnthropicDialect) -> Self {
        Self {
            settings: Settings::Messages(dialect),
            ..Self::new(provider)
        }
    }

    pub(super) fn apply_settings(&self, options: &mut Value) {
        let overrides = match (&self.dialect, &self.settings) {
            #[cfg(feature = "wire-responses")]
            (super::Dialect::OpenAi(_), Settings::Responses(row)) => serde_json::json!(row),
            #[cfg(feature = "wire-openai-chat-completions")]
            (super::Dialect::OpenAiChat(_), Settings::Chat(row)) => row.packet(),
            #[cfg(feature = "wire-anthropic-messages")]
            (super::Dialect::Anthropic(_), Settings::Messages(row)) => serde_json::json!(row),
            _ => Value::Null,
        };
        if let (Some(fields), Value::Object(patch)) = (options.as_object_mut(), overrides) {
            fields.extend(patch.into_iter().filter(|(_, v)| !v.is_null()));
        }
    }

    pub(super) fn suffix<'a>(&'a self, path: &'a str) -> &'a str {
        #[cfg(feature = "wire-openai-chat-completions")]
        if let (super::Dialect::OpenAiChat(_), Settings::Chat(chat)) = (&self.dialect, &self.settings) {
            return chat.path.as_deref().unwrap_or(path);
        }
        path
    }
}

#[cfg(feature = "wire-openai-chat-completions")]
impl ChatCompletionsDialect {
    fn packet(&self) -> Value {
        let mut fields = serde_json::json!(self);
        for key in [
            "maxTokensField",
            "structuredOutputs",
            "reasoningFormat",
            "reasoningReplay",
        ] {
            if let Some(field) = fields.get_mut(key).filter(|v| **v == "disabled") {
                *field = Value::Bool(false);
            }
        }
        fields
    }
}
