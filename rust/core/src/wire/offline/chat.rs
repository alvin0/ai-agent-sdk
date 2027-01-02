//! OpenAI Chat Completions and compatible streaming endpoints.
use super::{Decoder, ProtocolDefinition, ProtocolRequest, WireError, typed};
use crate::provider_http::call::named::ProviderConfig;
use crate::wire::chat;
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod errors;
pub use crate::protocol_ids::OPENAI_CHAT_COMPLETIONS as OPENAI_CHAT_COMPLETIONS_PROTOCOL_ID;
pub use crate::provider_http::call::named::{
    ChatCompletionsDialect, ChatReasoning, MaxTokensField, OpenAiChat, ReasoningReplay, StructuredOutputs,
};
pub use crate::wire::chat::{
    ParsedError as ParsedChatCompletionsError, StreamOptions as ChatCompletionsTranslateOptions, default_dialect,
    is_content_filtered, json_answer_from_reasoning, parse_body, transport_error,
};
pub use errors::*;

/// Standard Chat Completions settings. The default standalone dialect disables reasoning formatting.
#[derive(Default, Clone)]
pub struct ChatCompletionsProtocolDefinition {
    /// Streaming usage and role settings. HTTP-only fields have no effect here.
    pub provider: OpenAiChat,
    /// Overrides of the standard dialect, including think-tag recognition (on by default).
    pub options: ChatCompletionsDialect,
}

impl ProtocolDefinition for ChatCompletionsProtocolDefinition {
    type Request = WireRequest;

    fn id(&self) -> &'static str {
        OPENAI_CHAT_COMPLETIONS_PROTOCOL_ID
    }

    fn dialect(&self) -> Value {
        let mut dialect = default_dialect();
        let mut options = self.options.clone();
        options.think_tags = None;
        ProviderConfig::chat(self.provider.clone(), options).configure_wire(&mut dialect);
        dialect
    }

    fn endpoint_path(&self) -> &str {
        self.options.path.as_deref().unwrap_or(chat::ENDPOINT_PATH)
    }

    fn serialize(&self, request: &ProtocolRequest) -> Result<WireRequest, WireError> {
        typed(chat::serialize(request, &self.dialect())?)
    }

    fn serialize_body(&self, request: &ProtocolRequest) -> Result<String, WireError> {
        chat::serialize(request, &self.dialect()).map(|body| chat::stringify(&body))
    }

    fn translate(&self, request: &ProtocolRequest, display_name: &str) -> Decoder {
        let controls = ChatCompletionsTranslateOptions {
            think_tags: self.options.think_tags,
            model: Some(request.options.model.clone()),
            ..Default::default()
        };
        Decoder::chat(
            display_name,
            controls.with_format(request.options.output_format.as_ref()),
        )
    }
}

/// Source field preserved for replay.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatCompletionsReasoningField {
    /// Separate reasoning_content.
    ReasoningContent,
    /// Separate reasoning.
    Reasoning,
    /// Inline think tag.
    #[serde(rename = "think-tag")]
    ThinkTag,
}
record!(ChatCompletionsReasoningState { field: ChatCompletionsReasoningField } {});

/// Image resolution, automatic by default.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WireImageDetail {
    /// Let the model choose.
    Auto,
    /// Low resolution.
    Low,
    /// High resolution.
    High,
}

record!(ImageUrl { url: String } { detail: WireImageDetail });

/// A single part of a multimodal message.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WireContentPart {
    /// Text part.
    Text {
        /// Literal text.
        text: String,
    },
    /// Remote or embedded image.
    ImageUrl {
        /// URL and optional resolution.
        image_url: ImageUrl,
    },
}

/// Message body, possibly absent for a tool call.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Content {
    /// Plain text.
    Text(String),
    /// Ordered user content.
    Parts(Vec<WireContentPart>),
}

record!(FunctionCall { name: String, arguments: String } {});
record!(WireToolCall { id: String, r#type: String, function: FunctionCall } {});
record!(WireMessage { role: String } {
    content: Content, tool_calls: Vec<WireToolCall>, reasoning_content: String, reasoning: String,
    tool_call_id: String, refusal: String
});
record!(Function { name: String } { description: String, parameters: Value, strict: bool });
record!(WireFunctionTool { r#type: String, function: Function } {});
/// Only function tools are supported on this wire.
pub type WireTool = WireFunctionTool;

/// A named function or selection policy.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WireToolChoice {
    /// auto, none or required.
    Policy(String),
    /// Named function.
    Function(Box<WireFunctionTool>),
}
record!(Schema { name: String, schema: Value, strict: bool } {});
record!(WireResponseFormat { r#type: String } { json_schema: Schema });
record!(WireStreamOptions {} { include_usage: bool });
record!(Thinking { r#type: String } {});

/// Stop text or a list of alternatives.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Stop {
    /// Single stop word.
    One(String),
    /// Multiple stop sequences.
    Many(Vec<String>),
}

record!(WireRequest { model: String, messages: Vec<WireMessage>, stream: bool } {
    stream_options: WireStreamOptions, max_tokens: u32, max_completion_tokens: u32, temperature: f64,
    top_p: f64, frequency_penalty: f64, presence_penalty: f64, stop: Stop, seed: i64, reasoning_effort: String,
    thinking: Thinking, tools: Vec<WireTool>, tool_choice: WireToolChoice, parallel_tool_calls: bool,
    response_format: WireResponseFormat, prompt_cache_key: String, user: String
});
record!(WirePromptTokensDetails {} { cached_tokens: u64 });
record!(WireCompletionTokensDetails {} { reasoning_tokens: u64 });
record!(WireUsage {} {
    prompt_tokens: u64, prompt_tokens_details: WirePromptTokensDetails, completion_tokens: u64,
    completion_tokens_details: WireCompletionTokensDetails, total_tokens: u64
});

/// Provider finish marker.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireFinishReason {
    /// Completed normally.
    Stop,
    /// Output budget exhausted.
    Length,
    /// Tool invocation.
    ToolCalls,
    /// Safety filter.
    ContentFilter,
    /// Legacy tool invocation.
    FunctionCall,
}
record!(FunctionDelta {} { name: String, arguments: String });
record!(WireToolCallDelta { index: u32 } { id: String, r#type: String, function: FunctionDelta });
record!(WireChoiceDelta {} {
    role: String, content: String, refusal: String, reasoning_content: String, reasoning: String,
    tool_calls: Vec<WireToolCallDelta>
});
record!(WireStreamChoice {} { index: u32, delta: WireChoiceDelta, finish_reason: WireFinishReason });
record!(WireStreamChunk {} {
    id: String, object: String, created: u64, model: String, choices: Vec<WireStreamChoice>,
    usage: WireUsage, error: WireErrorBody
});
record!(ChoiceMessage {} { role: String, content: String, refusal: String, tool_calls: Vec<WireToolCall> });
record!(WireChoice {} { index: u32, message: ChoiceMessage, finish_reason: WireFinishReason });
record!(WireResponse {} {
    id: String, object: String, created: u64, model: String, choices: Vec<WireChoice>,
    usage: WireUsage, error: WireErrorBody
});
