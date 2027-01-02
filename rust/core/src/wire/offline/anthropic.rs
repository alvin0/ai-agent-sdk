//! Anthropic Messages requests, citations, prompt caching and streaming.
use super::{Decoder, ProtocolDefinition, ProtocolRequest, WireError, typed};
use crate::provider_http::call::named::ProviderConfig;
use crate::wire::anthropic;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub use crate::protocol_ids::ANTHROPIC_MESSAGES as ANTHROPIC_MESSAGES_PROTOCOL_ID;
pub use crate::provider_http::call::named::{
    Anthropic, AnthropicDialect, AnthropicReasoningFormat, CacheTtl, Thinking,
};
pub use anthropic::{DEFAULT_MAX_TOKENS, DEFAULT_THINKING_BUDGETS, VERSION as ANTHROPIC_VERSION};

/// Token budgets per effort. The default entries are [DEFAULT_THINKING_BUDGETS].
pub type ThinkingBudgets = BTreeMap<String, u32>;

/// Options for replay without a full request.
#[derive(Default, Clone, Copy)]
pub struct AnthropicTranslateOptions {
    /// Expect a JSON schema reply. Defaults to false.
    pub json_output: bool,
}

impl AnthropicTranslateOptions {
    /// Open a fresh decoder with these output controls.
    pub fn translate(self, display_name: &str) -> Decoder {
        Decoder::messages(display_name, self.json_output)
    }
}

/// Standard Messages settings. No beta headers or caching by default.
#[derive(Default, Clone)]
pub struct AnthropicMessagesProtocolDefinition {
    /// Version, beta and prompt caching. HTTP authentication is ignored.
    pub provider: Anthropic,
    /// Optional overrides of the protocol defaults.
    pub options: AnthropicDialect,
}

impl ProtocolDefinition for AnthropicMessagesProtocolDefinition {
    type Request = WireRequest;

    fn id(&self) -> &'static str {
        ANTHROPIC_MESSAGES_PROTOCOL_ID
    }

    fn dialect(&self) -> Value {
        let mut dialect = anthropic::default_dialect();
        ProviderConfig::messages(self.provider.clone(), self.options.clone()).configure_wire(&mut dialect);
        dialect
    }

    fn endpoint_path(&self) -> &str {
        anthropic::ENDPOINT_PATH
    }

    fn protocol_headers(&self) -> BTreeMap<String, String> {
        serde_json::from_value(anthropic::headers(&self.dialect())).unwrap_or_default()
    }

    fn serialize(&self, request: &ProtocolRequest) -> Result<WireRequest, WireError> {
        typed(anthropic::serialize(request, &self.dialect())?)
    }

    fn serialize_body(&self, request: &ProtocolRequest) -> Result<String, WireError> {
        anthropic::serialize_body(request, &self.dialect())
    }

    fn translate(&self, request: &ProtocolRequest, display_name: &str) -> Decoder {
        Decoder::anthropic(display_name, Some(request))
    }
}

record!(AnthropicReasoningState { kind: String } { signature: String, data: String });
record!(WireImageSource { r#type: String } { media_type: String, data: String, url: String });
record!(WireDocumentSource { r#type: String } { media_type: String, data: String, url: String, file_id: String });
record!(WireCacheControl { r#type: String } { ttl: String });
record!(WireCitation { r#type: String } {});
record!(WireToolResultContent { r#type: String } { text: String, source: WireImageSource });
record!(WireServerToolUseBlock { r#type: String, id: String, name: String, input: Value } {
    cache_control: WireCacheControl
});
record!(WireWebSearchToolResultBlock { r#type: String, tool_use_id: String, content: Value } {
    caller: Value, cache_control: WireCacheControl
});

/// Citation metadata for a text answer or document input.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Citations {
    /// References on a text block.
    References(Vec<WireCitation>),
    /// Request citations for a document.
    Document {
        /// Enable citations for this document.
        enabled: bool,
    },
}

/// Tool results can include text, images or a provider-specific search payload.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum ResultContent {
    /// Plain text.
    Text(String),
    /// Multimodal content.
    Parts(Vec<WireToolResultContent>),
    /// Native search results.
    Search(Value),
}
record!(WireRequestBlock { r#type: String } {
    text: String, citations: Citations, source: WireDocumentSource, title: String, context: String,
    id: String, name: String, input: Value, tool_use_id: String, content: ResultContent, is_error: bool,
    thinking: String, signature: String, data: String, caller: Value, cache_control: WireCacheControl
});
record!(WireMessage { role: String, content: Vec<WireRequestBlock> } {});
record!(WireFunctionTool { name: String, description: String, input_schema: Value } {
    cache_control: WireCacheControl
});
record!(Location { r#type: String } { city: String, region: String, country: String, timezone: String });
record!(WireWebSearchTool { r#type: String, name: String } {
    max_uses: u32, allowed_domains: Vec<String>, blocked_domains: Vec<String>, user_location: Location,
    cache_control: WireCacheControl
});

/// Tool available in a Messages request.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WireTool {
    /// Client-side function.
    Function(WireFunctionTool),
    /// Native search.
    WebSearch(WireWebSearchTool),
}

record!(WireSystemBlock { r#type: String, text: String } { cache_control: WireCacheControl });
record!(WireToolChoice { r#type: String } { name: String });
record!(WireThinking { r#type: String } { budget_tokens: u32 });
record!(Format { r#type: String, schema: Value } {});
record!(WireOutputConfig {} { format: Format, effort: String });

/// A plain instruction or cache-controlled system blocks.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum System {
    /// Plain text.
    Text(String),
    /// Ordered instruction blocks.
    Blocks(Vec<WireSystemBlock>),
}
record!(WireRequest { model: String, max_tokens: u32, messages: Vec<WireMessage> } {
    system: System, tools: Vec<WireTool>, tool_choice: WireToolChoice, temperature: f64, top_p: f64,
    stop_sequences: Vec<String>, thinking: WireThinking, output_config: WireOutputConfig, stream: bool
});
record!(WireUsage {} {
    input_tokens: u64, output_tokens: u64, cache_creation_input_tokens: u64, cache_read_input_tokens: u64
});

/// Stop marker on a message delta.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WireStopReason {
    /// Normal completion.
    EndTurn,
    /// Output cap reached.
    MaxTokens,
    /// Requested stop marker.
    StopSequence,
    /// A tool is required.
    ToolUse,
    /// The provider paused its work.
    PauseTurn,
    /// The provider declined.
    Refusal,
}

record!(WireResponseBlock { r#type: String } {
    text: String, thinking: String, signature: String, data: String, id: String, name: String,
    input: Value, tool_use_id: String, content: Value, caller: Value
});
record!(WireDelta {} {
    r#type: String, text: String, partial_json: String, thinking: String, signature: String,
    citation: WireCitation, stop_reason: WireStopReason, stop_sequence: String
});
record!(StartMessage {} { id: String, model: String, usage: WireUsage });
record!(WireStreamEvent { r#type: String } {
    message: StartMessage, index: u32, content_block: WireResponseBlock, delta: WireDelta,
    usage: WireUsage, error: WireErrorBody
});
record!(WireErrorBody {} { r#type: String, message: String });
record!(WireErrorResponse {} { r#type: String, error: WireErrorBody });
