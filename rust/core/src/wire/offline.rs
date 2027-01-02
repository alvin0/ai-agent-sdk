//! Standalone wire codecs for custom transports and recorded server-sent events.
//!
//! Enable `provider-http-codecs`. Each call to [ProtocolDefinition::translate] creates
//! independent state. Feed complete events in order and call [Decoder::finish] once at EOF.
//! No client, credentials, connection pool or Tokio runtime is required.
mod decoder;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::BTreeMap;

pub use crate::http::SseEvent as ProtocolSseEvent;
pub use crate::model::{
    BinaryBytes, BlockType, ContentBlock, ErrorCause, FinishReason, GenerateOptions, KnownStreamChunk, Message,
    ModelErrorCode, OutputFormat, ProtocolRequest, ReasoningEffort, StreamChunk as ProtocolStreamChunk, ToolChoice,
    ToolDefinition, UsageCounters, WireError,
};
pub use decoder::Decoder;

/// A reusable protocol definition. Use the default implementation for the standard dialect.
pub trait ProtocolDefinition {
    /// Serializable request specific to this protocol.
    type Request: DeserializeOwned + Serialize;

    /// Stable protocol identifier.
    fn id(&self) -> &'static str;

    /// Effective wire settings, including protocol defaults.
    fn dialect(&self) -> Value;

    /// Path relative to the API root.
    fn endpoint_path(&self) -> &str;

    /// Additional HTTP headers, empty by default. Authentication belongs to the transport.
    fn protocol_headers(&self) -> BTreeMap<String, String> {
        BTreeMap::new()
    }

    /// Build a typed request. For deeply nested tool replay prefer [Self::serialize_body].
    fn serialize(&self, request: &ProtocolRequest) -> Result<Self::Request, WireError>;

    /// Encode directly for transport, preserving tool replay beyond the JSON tree depth limit.
    fn serialize_body(&self, request: &ProtocolRequest) -> Result<String, WireError>;

    /// Start a new stream using the request's controls and a provider name for diagnostics.
    fn translate(&self, request: &ProtocolRequest, display_name: &str) -> Decoder;
}

fn typed<T: DeserializeOwned>(body: Value) -> Result<T, WireError> {
    serde_json::from_value(body).map_err(|error| WireError::new(ModelErrorCode::InvalidRequest, error.to_string()))
}

// Records keep provider extensions when a custom transport reads, edits and resends a payload.
// The first group is required. Absent optional fields stay absent on serialization.
macro_rules! record {
    ($name:ident { $($key:ident: $ty:ty),* $(,)? } { $($opt:ident: $field:ty),* $(,)? }) => {
        #[doc = concat!(stringify!($name), " in the provider's wire format. Optional fields default to absent.")]
        #[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
        pub struct $name {
            $(
                #[doc = concat!("Required wire field `", stringify!($key), "`.")]
                pub $key: $ty,
            )*
            $(
                #[doc = concat!("Optional wire field `", stringify!($opt), "`. Omitted by default.")]
                #[serde(skip_serializing_if = "Option::is_none")]
                pub $opt: Option<$field>,
            )*
            /// Additional provider-specific fields. Empty by default.
            #[serde(flatten)]
            pub extensions: serde_json::Map<String, serde_json::Value>,
        }
    };
}

pub mod anthropic;
pub mod chat;
pub mod gemini;
pub mod responses;
