//! OpenAI Responses requests, replay and streamed output.
use super::{Decoder, ProtocolDefinition, ProtocolRequest, WireError, typed};
use crate::provider_http::call::named::ProviderConfig;
use crate::wire::responses;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use crate::protocol_ids::OPENAI_RESPONSES as OPENAI_RESPONSES_PROTOCOL_ID;
pub use crate::provider_http::call::named::{OpenAi, ReasoningSummary, ResponsesDialect};

/// Standard Responses settings. Storage is off and encrypted reasoning is requested by default.
#[derive(Default, Clone)]
pub struct ResponsesProtocolDefinition {
    /// Storage and prompt cache key. HTTP-only fields have no effect here.
    pub provider: OpenAi,
    /// Optional overrides of the protocol defaults.
    pub options: ResponsesDialect,
}

impl ProtocolDefinition for ResponsesProtocolDefinition {
    type Request = WireRequest;

    fn id(&self) -> &'static str {
        OPENAI_RESPONSES_PROTOCOL_ID
    }

    fn dialect(&self) -> Value {
        let mut dialect = responses::default_dialect();
        ProviderConfig::responses(self.provider.clone(), self.options.clone()).configure_wire(&mut dialect);
        dialect
    }

    fn endpoint_path(&self) -> &str {
        responses::ENDPOINT_PATH
    }

    fn serialize(&self, request: &ProtocolRequest) -> Result<WireRequest, WireError> {
        typed(responses::serialize(request, &self.dialect())?)
    }

    fn serialize_body(&self, request: &ProtocolRequest) -> Result<String, WireError> {
        responses::serialize(request, &self.dialect()).map(|body| responses::stringify(&body))
    }

    fn translate(&self, request: &ProtocolRequest, display_name: &str) -> Decoder {
        Decoder::responses(display_name, Some(request))
    }
}

/// Detail requested for an input image. Omit to use the model default.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WireImageDetail {
    /// Let the provider choose.
    Auto,
    /// Low resolution.
    Low,
    /// High resolution.
    High,
    /// Original resolution.
    Original,
}

record!(WireContentPart { r#type: String } {
    text: String, image_url: String, detail: WireImageDetail, file_id: String, filename: String,
    file_data: String, file_url: String, annotations: Vec<WireTextAnnotation>
});
record!(WireTextAnnotation { r#type: String, url: String } {
    title: String, start_index: u32, end_index: u32
});
record!(WireReasoningSummary { r#type: String, text: String } {});
record!(WireReasoningContent { r#type: String, text: String } {});

/// Replay text or structured multimodal tool output.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolOutput {
    /// Plain text.
    Text(String),
    /// Content parts in provider order.
    Parts(Vec<WireContentPart>),
}

/// A message, tool exchange, reasoning trace or native tool call.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WireInputItem {
    /// A message and its optional phase.
    Message {
        /// Sender of the message.
        role: String,
        /// Ordered text, image or document parts.
        content: Vec<WireContentPart>,
        /// Optional commentary or final answer phase.
        #[serde(skip_serializing_if = "Option::is_none")]
        phase: Option<String>,
    },
    /// A previous tool call.
    FunctionCall {
        /// Tool correlation id.
        call_id: String,
        /// Tool name.
        name: String,
        /// JSON arguments preserved as text.
        arguments: String,
        /// Optional provider item id.
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    /// Result referring to a previous call.
    FunctionCallOutput {
        /// Tool correlation id.
        call_id: String,
        /// Text or rich output.
        output: ToolOutput,
    },
    /// Previous reasoning and its replay data.
    Reasoning(ReasoningItem),
    /// Provider web search.
    WebSearchCall(NativeCall),
    /// Provider image generation.
    ImageGenerationCall(NativeCall),
}
record!(ReasoningItem { summary: Vec<WireReasoningSummary> } {
    id: String, content: Vec<WireReasoningContent>, encrypted_content: String
});
record!(NativeCall {} { id: String, status: String, action: Value, result: String });
record!(WireFunctionTool { r#type: String, name: String, description: String, strict: bool, parameters: Value } {});
record!(WireNativeTool { r#type: String } {});

/// Function schema or provider-defined tool.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WireTool {
    /// Client-side function.
    Function(WireFunctionTool),
    /// Native tool with protocol-specific fields.
    Native(WireNativeTool),
}

/// Automatic policy or designated tool.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WireToolChoice {
    /// auto, none or required.
    Policy(String),
    /// Named function or native tool.
    Tool(SelectedTool),
}
record!(SelectedTool { r#type: String } { name: String });
record!(WireReasoning {} { effort: String, summary: String });
record!(WireTextControls {} { format: WireTextFormat, verbosity: String });
record!(WireTextFormat { r#type: String } { name: String, schema: Value, strict: bool });
record!(WireRequest { model: String, input: Vec<WireInputItem>, stream: bool } {
    instructions: String, tools: Vec<WireTool>, tool_choice: WireToolChoice, parallel_tool_calls: bool,
    reasoning: WireReasoning, text: WireTextControls, store: bool, include: Vec<String>, prompt_cache_key: String,
    max_output_tokens: u32, temperature: f64, top_p: f64
});
record!(WireInputTokensDetails {} { cached_tokens: u64, cache_write_tokens: u64 });
record!(WireOutputTokensDetails {} { reasoning_tokens: u64 });
record!(WireUsage {} {
    input_tokens: u64, input_tokens_details: WireInputTokensDetails, output_tokens: u64,
    output_tokens_details: WireOutputTokensDetails, total_tokens: u64
});
record!(WireOutputItem {} {
    id: String, r#type: String, role: String, content: Value, summary: Value, encrypted_content: String,
    call_id: String, name: String, arguments: String, phase: String, status: String, action: Value, result: String
});
record!(WireErrorBody {} { r#type: String, code: String, message: String });
record!(WireIncompleteDetails {} { reason: String });
record!(WireResponse {} {
    id: String, status: String, usage: WireUsage, error: WireErrorBody, incomplete_details: WireIncompleteDetails
});
record!(WireStreamEvent {} {
    r#type: String, response: WireResponse, item: WireOutputItem, item_id: String, output_index: u32,
    content_index: u32, summary_index: u32, delta: String, text: String, partial_image_b64: String,
    partial_image_index: u32, code: String, message: String
});

/// State retained on a reasoning block. All fields are optional.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResponsesReasoningState {
    /// Optional response item identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Optional encrypted replay data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encrypted_content: Option<String>,
    /// Summary segments, when reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<Vec<String>>,
    /// Reasoning segments, when reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<Vec<String>>,
}
