//! Receipts for the two scalar operations of a direct iterator. A listener
//! still has its own acknowledgement, including the stamp taken after yield.
use super::{Completion, EffectId, Metadata, Payload, Resume, WireFault, engine};
use crate::model::{KnownStreamChunk, StreamChunk};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Inline {
    Listen(String, f64),
    Delta(u32, String, f64, f64, f64, String, f64),
}

impl Inline {
    pub(super) fn receipt(self, id: EffectId) -> Result<(Resume, bool), WireFault> {
        let (completion, at, now) = match self {
            Self::Listen(at, now) => (Completion::Listened { id }, at, now),
            Self::Delta(index, text, start, opened, last, at, now) => {
                let (chunk, size) = text_chunk(index, text)?;
                let reply = Completion::Model {
                    id,
                    chunks: vec![chunk],
                    sizes: vec![size],
                    wait: Some(engine::turn::ReadReceipt::completed(start, opened, last)),
                    eof: false,
                };
                (reply, at, now)
            }
        };
        Ok(Payload(completion, Vec::new(), at, now, None, Metadata::default(), false).complete(Some))
    }
}

pub(super) fn text_chunk(index: u32, text: String) -> Result<(StreamChunk, usize), WireFault> {
    let fixed = r#"{"type":"text-delta","index":0,"text":""}"#.len() - 3;
    let size = fixed + index.to_string().len() + engine::session_stream::string_bytes(&text)?;
    let value = KnownStreamChunk::TextDelta {
        index: index.into(),
        text,
        extra: Default::default(),
    };
    Ok((StreamChunk::Known(value), size))
}
