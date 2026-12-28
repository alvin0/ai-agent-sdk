//! A byte reply can satisfy one granted model read. The ordinary run owns
//! validation, byte charges, deadlines, draft changes and publication.
use super::{Completion, Fault, JsonSession, WireFault, engine, read};
use crate::{
    model::{KnownStreamChunk, StreamChunk},
    provider_http::{Feed, stream::Packet},
};
use serde_json::Value;

// The private translator already owns this string. Only an exact ordinary
// delta can use its UTF-8 width directly. Extensions retain their wire charge.
fn body_chunk(mut chunk: Value) -> Result<(StreamChunk, usize), WireFault> {
    if let Some(fields) = chunk.as_object_mut()
        && fields.len() == 3
        && fields.get("type").and_then(Value::as_str) == Some("text-delta")
        && let Some(index) = fields
            .get("index")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
        && let Some(Value::String(text)) = fields.get_mut("text")
        && !text.contains(crate::js_json_utf16::MARKER)
    {
        return text_chunk(index, std::mem::take(text));
    }
    let mut raw = String::new();
    crate::js_json::write_value(&chunk, &mut raw, crate::js_json::js_number);
    Ok((
        engine::turn::decode_chunk(&raw),
        crate::js_json_utf16::decode(raw).len(),
    ))
}

fn text_chunk(index: u32, text: String) -> Result<(StreamChunk, usize), WireFault> {
    let fixed = r#"{"type":"text-delta","index":0,"text":""}"#.len() - 3;
    let size = fixed + index.to_string().len() + engine::session_stream::string_bytes(&text)?;
    let value = KnownStreamChunk::TextDelta {
        index,
        text,
        extra: Default::default(),
    };
    Ok((StreamChunk::Known(value), size))
}

impl JsonSession {
    fn pending_model(&self, ordinal: f64) -> Result<engine::EffectId, WireFault> {
        let active = self.active.as_ref().ok_or(WireFault::Run(Fault::Finished))?;
        let &[engine::Pending::Model(id)] = active.run.pending.as_slice() else {
            return Err(WireFault::Run(Fault::CompletionOrder));
        };
        if ordinal != f64::from(id.0) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        Ok(id)
    }

    pub fn resume_body(&mut self, feed: &Feed, bytes: Option<Vec<u8>>, times: &[f64]) -> Result<String, WireFault> {
        let &[ordinal, start, opened, now, waiting] = times else {
            return Err(WireFault::Run(Fault::CompletionKind));
        };
        let id = self.pending_model(ordinal)?;
        let chunk = match feed.advance(bytes, now) {
            Packet::Read { delay, .. } => return Ok(super::super::publication::packet::demand(delay)),
            Packet::External => return Ok(String::new()),
            Packet::Chunk(chunk) => chunk,
        };
        self.finish_read(id, body_chunk(chunk)?, (start, opened, now, waiting != 0.))
    }

    pub fn resume_text(&mut self, index: u32, text: String, times: &[f64]) -> Result<String, WireFault> {
        let &[ordinal, start, opened, now] = times else {
            return Err(WireFault::Run(Fault::CompletionKind));
        };
        let id = self.pending_model(ordinal)?;
        self.finish_read(id, text_chunk(index, text)?, (start, opened, now, true))
    }

    fn finish_read(
        &mut self,
        id: engine::EffectId,
        (chunk, size): (StreamChunk, usize),
        (start, opened, now, waiting): (f64, f64, f64, bool),
    ) -> Result<String, WireFault> {
        let reply = Completion::Model {
            id,
            chunks: vec![chunk],
            sizes: vec![size],
            wait: Some(engine::turn::ReadReceipt::completed(start, opened, now)),
            eof: false,
        };
        let result = self.accept_resume(read(reply, now), waiting, true);
        if let (Err(fault), Some(active)) = (&result, &mut self.active) {
            active.refuse(fault);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn private_width_matches_the_wire_receipt() -> Result<(), Box<dyn std::error::Error>> {
        for index in [0, 9, 10, 100, u32::MAX] {
            for text in ["", "é𐐀", "\n\u{001f}\\\"", "plain"] {
                let chunk = serde_json::json!({"type":"text-delta","text":text,"index":index});
                let wire = serde_json::to_string(&chunk)?;
                let (decoded, width) = super::body_chunk(chunk)?;
                assert_eq!(width, wire.len());
                assert_eq!(
                    serde_json::to_value(decoded)?,
                    serde_json::from_str::<serde_json::Value>(&wire)?
                );
            }
        }
        Ok(())
    }
}
