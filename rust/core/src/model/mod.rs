//! Provider-neutral JSON contracts shared by the wire codecs.

mod error;
mod message;
mod request;
mod stream;

pub use error::{ErrorCause, ModelErrorCode, WireError};
pub use message::{BinaryBytes, BlockType, ContentBlock, Message};
pub use request::{GenerateOptions, OutputFormat, ProtocolRequest, ReasoningEffort, ToolChoice, ToolDefinition};
pub use stream::{FinishReason, KnownStreamChunk, StreamChunk, UsageCounters};

use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};

pub type ExtraFields = Map<String, Value>;

// Option's default deserializer collapses explicit null into absence. Some
// providers report malformed counters or private state as null, which must survive.
fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}
