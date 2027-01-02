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
        index: u64,
        block_type: String,
        #[serde(flatten)]
        extra: ExtraFields,
    },
    TextDelta {
        index: u64,
        text: String,
        #[serde(flatten)]
        extra: ExtraFields,
    },
    ReasoningDelta {
        index: u64,
        text: String,
        #[serde(flatten)]
        extra: ExtraFields,
    },
    ImageDelta {
        index: u64,
        item_id: String,
        data: String,
        media_type: String,
        #[serde(flatten)]
        extra: ExtraFields,
    },
    ToolCallDelta {
        index: u64,
        id: String,
        arguments_delta: String,
        #[serde(flatten)]
        extra: ExtraFields,
    },
    BlockEnd {
        index: u64,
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

impl StreamChunk {
    // JavaScript-compatible codecs may emit block index 0.0, which would turn a
    // typed chunk into an unknown extension. Counts likewise need integer spelling
    // for Rust consumers. Preserve malformed counters for the accounting policy.
    pub(crate) fn from_wire(mut row: Value) -> serde_json::Result<Self> {
        if let Some(index) = row.get_mut("index") {
            wire_integer(index);
        }
        if let Some(usage) = row.get_mut("usage").and_then(Value::as_object_mut) {
            for (_, count) in usage.iter_mut().filter(|(key, _)| key.ends_with("Tokens")) {
                wire_integer(count);
            }
        }
        serde_json::from_value(row)
    }
}

fn wire_integer(value: &mut Value) {
    if value.is_f64()
        && let Some(number) = value.as_f64()
        && let Ok(integer) = ryu_js::Buffer::new().format(number).parse::<u64>()
    {
        *value = Value::from(integer);
    }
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
