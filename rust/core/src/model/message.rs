use super::ExtraFields;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub role: String,
    pub content: Vec<ContentBlock>,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// Extension blocks and provider-specific metadata retain their original JSON.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ContentBlock {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(flatten)]
    pub fields: ExtraFields,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BlockType {
    Text,
    Reasoning,
    Image,
    Document,
    ToolCall,
    ToolResult,
    NativeToolCall,
}

/// A typed byte array crossing the host boundary. Public image and document
/// sources already use base64 strings and need no conversion.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BinaryBytes {
    #[serde(rename = "$bytes")]
    pub base64: String,
    #[serde(flatten)]
    pub extra: ExtraFields,
}
