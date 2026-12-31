//! Decode common deltas without buffering tagged fields and flattening an empty extension map.
use crate::model::{ContentBlock, FinishReason, KnownStreamChunk, StreamChunk, UsageCounters};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    TextDelta,
    ReasoningDelta,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delta {
    r#type: Kind,
    index: u64,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Block<'a> {
    #[serde(rename = "type")]
    _kind: &'a str,
    index: u64,
    block: ContentBlock,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Usage<'a> {
    #[serde(rename = "type")]
    _kind: &'a str,
    usage: Box<UsageCounters>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Finish<'a> {
    #[serde(rename = "type")]
    _kind: &'a str,
    reason: FinishReason,
}

// The exact leading field selects a concrete decoder. This avoids buffering
// the entire nested payload in serde Content for the internally tagged enum.
// Duplicate or additional envelope fields still use the open wire contract.
fn ordinary(raw: &str) -> Option<KnownStreamChunk> {
    let extra = Default::default();
    if raw.starts_with(r#"{"type":"block-end","#) {
        let Block { block, index, .. } = serde_json::from_str(raw).ok()?;
        Some(KnownStreamChunk::BlockEnd { block, index, extra })
    } else if raw.starts_with(r#"{"type":"usage","#) {
        let Usage { usage, .. } = serde_json::from_str(raw).ok()?;
        Some(KnownStreamChunk::Usage { usage, extra })
    } else if raw.starts_with(r#"{"type":"finish","#) {
        let Finish { reason, .. } = serde_json::from_str(raw).ok()?;
        Some(KnownStreamChunk::Finish { reason, extra })
    } else {
        None
    }
}

pub(in crate::run_engine) fn decode_chunk(raw: &str) -> StreamChunk {
    // The prefix is only a hint. Any additional fields (including phase and
    // reasoning kind) must pass through the open chunk decoder unchanged.
    if (raw.starts_with(r#"{"type":"text-delta","#) || raw.starts_with(r#"{"type":"reasoning-delta","#))
        && let Ok(Delta {
            r#type: kind,
            index,
            text,
        }) = serde_json::from_str(raw)
    {
        let extra = Default::default();
        return StreamChunk::Known(match kind {
            Kind::TextDelta => KnownStreamChunk::TextDelta { index, text, extra },
            Kind::ReasoningDelta => KnownStreamChunk::ReasoningDelta { index, text, extra },
        });
    }
    if let Some(chunk) = ordinary(raw) {
        return StreamChunk::Known(chunk);
    }
    serde_json::from_str::<KnownStreamChunk>(raw)
        .map(StreamChunk::Known)
        .or_else(|_| serde_json::from_str::<StreamChunk>(raw))
        .unwrap_or_else(|_| StreamChunk::Extension {
            kind: String::new(),
            fields: Default::default(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_chunks_and_fallbacks_preserve_the_open_contract() -> serde_json::Result<()> {
        for row in [
            r#"{"type":"block-end","index":0,"block":{"type":"tool-call","name":"x","arguments":"{}"}}"#,
            r#"{"type":"block-end","index":0,"block":{"type":"text","text":"t"},"vendor":true}"#,
            r#"{"type":"usage","usage":{"inputTokens":1,"credits":1.25,"totalTokens":null}}"#,
            r#"{"type":"finish","reason":{"kind":"error","failure":{"message":"stop"}}}"#,
            r#"{"type":"finish","reason":{"kind":"stop"},"metadata":{}}"#,
            r#"{"type":"text-delta","index":1,"text":"é\n"}"#,
            r#"{"type":"reasoning-delta","text":"a","index":0}"#,
            r#"{"type":"text-delta","index":0,"text":"a","phase":"commentary"}"#,
            r#"{"type":"reasoning-delta","index":2,"kind":"summary","text":"a"}"#,
            r#"{"type":"text-delta","index":-1,"text":"a"}"#,
        ] {
            let expected = serde_json::from_str::<StreamChunk>(row)?;
            assert_eq!(
                serde_json::to_value(decode_chunk(row))?,
                serde_json::to_value(expected)?
            );
        }
        Ok(())
    }
}
