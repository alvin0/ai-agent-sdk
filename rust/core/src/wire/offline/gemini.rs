//! Gemini Interactions requests, thought replay and stream events.
use super::{Decoder, ProtocolDefinition, ProtocolRequest, typed};
use crate::provider_http::call::named::ProviderConfig;
use crate::wire::gemini;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use crate::protocol_ids::GEMINI_INTERACTIONS as GEMINI_INTERACTIONS_PROTOCOL_ID;
pub use crate::provider_http::call::named::Gemini;

/// Standard Interactions settings. Storage is off and thought summaries are automatic by default.
#[derive(Default, Clone)]
pub struct GeminiInteractionsProtocolDefinition {
    /// Storage and thinking summary controls. HTTP authentication is ignored.
    pub options: Gemini,
}

impl ProtocolDefinition for GeminiInteractionsProtocolDefinition {
    type Request = WireRequest;

    fn id(&self) -> &'static str {
        GEMINI_INTERACTIONS_PROTOCOL_ID
    }

    fn dialect(&self) -> Value {
        let mut dialect = gemini::default_dialect();
        ProviderConfig::new(self.options.clone()).configure_wire(&mut dialect);
        dialect
    }

    fn endpoint_path(&self) -> &str {
        gemini::ENDPOINT_PATH
    }

    fn serialize(&self, request: &ProtocolRequest) -> Result<WireRequest, super::WireError> {
        typed(gemini::serialize(request, &self.dialect())?)
    }

    fn serialize_body(&self, request: &ProtocolRequest) -> Result<String, super::WireError> {
        gemini::serialize_body(request, &self.dialect())
    }

    fn translate(&self, _: &ProtocolRequest, display_name: &str) -> Decoder {
        Decoder::gemini(display_name)
    }
}

record!(WireTextContent { r#type: String, text: String } { annotations: Vec<WireAnnotation> });
record!(WireImageContent { r#type: String } { data: String, uri: String, mime_type: String, resolution: String });
record!(WireDocumentContent { r#type: String } { data: String, uri: String, mime_type: String });

/// A single step content part.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WireContent {
    /// Text with optional annotations.
    Text(Text),
    /// Inline or referenced image.
    Image(Media),
    /// Inline or referenced document.
    Document(Media),
}
record!(Text { text: String } { annotations: Vec<WireAnnotation> });
record!(Media {} { data: String, uri: String, mime_type: String, resolution: String });

/// Result of a function invocation.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolOutput {
    /// Plain text.
    Text(String),
    /// Ordered content parts.
    Parts(Vec<WireContent>),
    /// Object returned by a tool.
    Object(serde_json::Map<String, Value>),
}

/// One step in the interaction history.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WireStep {
    /// User message.
    UserInput(Message),
    /// Model reply.
    ModelOutput(Message),
    /// Previous thought with replay signature.
    Thought(GeminiThoughtState),
    /// Tool request.
    FunctionCall(Call),
    /// Tool reply.
    FunctionResult(Reply),
}
record!(Message { content: Vec<WireContent> } {});
record!(GeminiThoughtState {} { signature: String, summary: Vec<WireContent> });
record!(Call { id: String, name: String, arguments: Value } {});
record!(Reply { call_id: String, result: ToolOutput } { name: String, is_error: bool });
record!(WireFunctionTool { r#type: String, name: String, description: String, parameters: Value } {});
record!(WireGoogleSearchTool { r#type: String, search_types: Vec<String> } {});

/// Tool available during generation.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WireTool {
    /// Local function.
    Function(WireFunctionTool),
    /// Native search.
    Search(WireGoogleSearchTool),
}
record!(AllowedTools { mode: String, tools: Vec<String> } {});

/// Tool selection.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WireToolChoice {
    /// auto, any or none.
    Policy(String),
    /// Restrict the available tools.
    Restricted {
        /// Mode and allowed names.
        allowed_tools: AllowedTools,
    },
}
record!(WireGenerationConfig {} {
    max_output_tokens: u32, temperature: f64, top_p: f64, stop_sequences: Vec<String>,
    thinking_level: String, thinking_summaries: String, tool_choice: WireToolChoice
});
record!(WireResponseFormat { r#type: String, mime_type: String } { schema: Value });
record!(WireRequest {
    model: String, input: Vec<WireStep>, stream: bool, store: bool, generation_config: WireGenerationConfig
} { system_instruction: String, tools: Vec<WireTool>, response_format: WireResponseFormat });
record!(WireAnnotation {} { r#type: String, url: String, title: String, start_index: u32, end_index: u32 });
record!(WireStepData {} {
    r#type: String, content: Value, summary: Value, signature: String, id: String, name: String, arguments: Value
});
record!(WireDelta {} {
    r#type: String, text: String, arguments: String, signature: String, content: Value, annotations: Value
});
record!(WireUsage {} {
    total_input_tokens: u64, total_output_tokens: u64, total_cached_tokens: u64, total_thought_tokens: u64,
    total_tool_use_tokens: u64, total_tokens: u64
});
record!(WireInteraction {} { id: String, status: String, usage: WireUsage });
record!(WireError {} { code: String, message: String });
record!(WireStreamEvent {} {
    event_type: String, index: u32, step: WireStepData, delta: WireDelta, interaction: WireInteraction, error: WireError
});
