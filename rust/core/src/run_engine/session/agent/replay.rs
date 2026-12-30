//! Adapter-owned replay data. Assembly aligns it with retained content in first-seen order.
use crate::{
    model::{ContentBlock, ExtraFields, Message},
    run_engine::ReasoningKind,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Adapter metadata for one completed block. Empty by default.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ReplayBlock(Value);

impl Default for ReplayBlock {
    fn default() -> Self {
        Self(Value::Object(ExtraFields::new()))
    }
}

impl ReplayBlock {
    /// Attach an opaque thought signature to this position. The block type is unspecified.
    pub fn signature(signature: impl Into<String>) -> Self {
        Self(json!({"thoughtSignature":signature.into()}))
    }

    /// Mark an image slot so a replacement placeholder cannot inherit its signature.
    pub fn image(mut self) -> Self {
        if let Some(fields) = self.0.as_object_mut() {
            fields.insert("blockType".into(), Value::String("image".into()));
        }
        self
    }

    /// The recorded signature, if present.
    pub fn thought_signature(&self) -> Option<&str> {
        self.0.get("thoughtSignature")?.as_str()
    }
}

/// Metadata returned with a successful model finish. The default is to omit the envelope.
/// Response and block metadata retain provider extensions when serialized.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReplayState {
    pub(crate) response: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocks: Option<Vec<ReplayBlock>>,
}

impl ReplayState {
    /// A response owned by the named protocol, with no block-specific metadata.
    pub fn new(protocol: impl Into<String>) -> Self {
        Self {
            response: json!({"protocol":protocol.into()}),
            blocks: None,
        }
    }

    /// One record per block in first-seen order. A count mismatch discards the entire envelope.
    pub fn with_blocks(mut self, blocks: Vec<ReplayBlock>) -> Self {
        self.blocks = Some(blocks);
        self
    }

    /// The protocol identifier, absent for providers without one.
    pub fn protocol(&self) -> Option<&str> {
        self.response.get("protocol")?.as_str()
    }

    /// Positional metadata, absent when the response is independent of block structure.
    pub fn blocks(&self) -> Option<&[ReplayBlock]> {
        self.blocks.as_deref()
    }

    pub(super) fn into_fields(self) -> ExtraFields {
        let mut fields = ExtraFields::from_iter([("response".into(), self.response)]);
        if let Some(blocks) = self.blocks {
            let rows = blocks.into_iter().map(|block| block.0).collect();
            fields.insert("blocks".into(), Value::Array(rows));
        }
        ExtraFields::from_iter([("replayState".into(), Value::Object(fields))])
    }
}

impl Message {
    /// Copy the model's replay envelope. Absent on ordinary messages or discarded responses.
    pub fn replay_state(&self) -> Option<ReplayState> {
        let source = self.extra.get("source")?;
        if source.get("kind")?.as_str()? != "model" {
            return None;
        }
        ReplayState::deserialize(source.get("replayState")?).ok()
    }
}

/// A completed reasoning block, including all provider-specific replay metadata.
#[derive(Debug, Clone)]
pub struct ReasoningBlock(ContentBlock);

impl ReasoningBlock {
    /// Create a block without provider state. [ReasoningKind::Unknown] leaves the kind unspecified.
    pub fn new(text: impl Into<String>, kind: ReasoningKind) -> Self {
        let mut fields = kind.fields();
        fields.insert("text".into(), Value::String(text.into()));
        Self(ContentBlock {
            kind: "reasoning".into(),
            fields,
        })
    }

    /// Retain the provider's signature. Absent by default.
    pub fn with_thought_signature(mut self, signature: impl Into<String>) -> Self {
        let state = self.0.fields.entry("providerState").or_insert_with(|| json!({}));
        if let Some(state) = state.as_object_mut() {
            state.insert("thoughtSignature".into(), Value::String(signature.into()));
        }
        self
    }

    /// Read an existing reasoning block without reconstructing its private state.
    /// Returns None for other kinds or blocks without text.
    pub fn from_block(block: ContentBlock) -> Option<Self> {
        (block.kind == "reasoning" && block.fields.get("text").is_some_and(Value::is_string)).then_some(Self(block))
    }

    /// Completed reasoning text, possibly empty for signature-only content.
    pub fn text(&self) -> &str {
        self.0.fields.get("text").and_then(Value::as_str).unwrap_or_default()
    }

    /// The provider's classification, or [ReasoningKind::Unknown] by default.
    pub fn kind(&self) -> ReasoningKind {
        ReasoningKind::from_chunk(self.0.fields.get("kind"))
    }
}

impl From<ReasoningBlock> for ContentBlock {
    fn from(value: ReasoningBlock) -> Self {
        value.0
    }
}
