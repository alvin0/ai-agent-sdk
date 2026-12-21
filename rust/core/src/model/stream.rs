use super::{ContentBlock, ExtraFields, present};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Reports stay untrusted until accounting validates their counters. Keep
/// explicit null and invalid counter values for that validator.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageCounters {
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<Value>,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<Value>,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<Value>,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<Value>,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<Value>,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<Value>,
    #[serde(flatten)]
    pub extra: ExtraFields,
}

/// The discriminator is open for provider-specific finish reasons. Aborted
/// and error reasons carry their structured failure in the fields map.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FinishReason {
    pub kind: String,
    #[serde(flatten)]
    pub fields: ExtraFields,
}

impl FinishReason {
    pub fn new(kind: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            fields: ExtraFields::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum StreamChunk {
    Known(KnownStreamChunk),
    Extension {
        #[serde(rename = "type")]
        kind: String,
        #[serde(flatten)]
        fields: ExtraFields,
    },
}

/// The open fields keep codec-specific metadata and preserve extensions to
/// existing variants while core gains more typed consumers.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum KnownStreamChunk {
    BlockStart {
        index: u32,
        block_type: String,
        #[serde(flatten)]
        extra: ExtraFields,
    },
    TextDelta {
        index: u32,
        text: String,
        #[serde(flatten)]
        extra: ExtraFields,
    },
    ReasoningDelta {
        index: u32,
        text: String,
        #[serde(flatten)]
        extra: ExtraFields,
    },
    ImageDelta {
        index: u32,
        item_id: String,
        data: String,
        media_type: String,
        #[serde(flatten)]
        extra: ExtraFields,
    },
    ToolCallDelta {
        index: u32,
        id: String,
        arguments_delta: String,
        #[serde(flatten)]
        extra: ExtraFields,
    },
    BlockEnd {
        index: u32,
        block: ContentBlock,
        #[serde(flatten)]
        extra: ExtraFields,
    },
    Usage {
        usage: Box<UsageCounters>,
        #[serde(flatten)]
        extra: ExtraFields,
    },
    UsageProgress {
        usage: Box<UsageCounters>,
        #[serde(flatten)]
        extra: ExtraFields,
    },
    Finish {
        reason: FinishReason,
        #[serde(flatten)]
        extra: ExtraFields,
    },
}

#[cfg(test)]
mod tests {
    use super::{KnownStreamChunk, StreamChunk};
    use serde_json::{Value, json};

    #[test]
    fn preserves_invalid_counters_and_extension_fields() -> serde_json::Result<()> {
        let report = json!({
            "type": "usage", "usage": { "inputTokens": null, "outputTokens": "invalid", "credits": 0 },
            "extraReport": { "source": "fixture" },
        });
        round_trip(&report)?;
        let decoded = serde_json::from_value::<StreamChunk>(report)?;
        assert!(matches!(decoded, StreamChunk::Known(KnownStreamChunk::Usage { .. })));
        round_trip(&json!({ "type": "provider-extension", "payload": [1, null] }))
    }

    fn round_trip(chunk: &Value) -> serde_json::Result<()> {
        let decoded = serde_json::from_value::<StreamChunk>(chunk.clone())?;
        assert_eq!(&serde_json::to_value(decoded)?, chunk);
        Ok(())
    }
}
