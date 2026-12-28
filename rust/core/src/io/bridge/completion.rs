use super::BridgeTask;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectId(pub u32);

pub enum EncodedReply {
    Json(String),
    Bytes(Option<Vec<u8>>),
    Failure(String),
    Unit,
}

pub struct EffectCompletion {
    pub id: EffectId,
    pub reply: EncodedReply,
}

enum Reply {
    Json(Value),
    Bytes(Option<Vec<u8>>),
    Failure(Value),
}

impl BridgeTask {
    /// Admit one wave of host completions before polling for the next wave.
    pub fn advance_json(
        &mut self,
        completions: impl IntoIterator<Item = EffectCompletion>,
        direct_emit: bool,
    ) -> serde_json::Result<String> {
        self.apply_completions(completions)?;
        if direct_emit {
            self.poll_direct_json()
        } else {
            self.poll_json()
        }
    }

    pub(crate) fn apply_completions(
        &self,
        completions: impl IntoIterator<Item = EffectCompletion>,
    ) -> serde_json::Result<()> {
        self.apply_wave(completions.into_iter().map(|reply| (reply, None)))
    }

    // Fetch supplies header rows as its only JSON capture. Preserve the
    // arrival order relative to sibling timer and cancellation completions.
    pub(crate) fn apply_wave(
        &self,
        completions: impl IntoIterator<Item = (EffectCompletion, Option<(u32, bool)>)>,
    ) -> serde_json::Result<()> {
        let replies = completions
            .into_iter()
            .map(|(EffectCompletion { id, reply }, head)| {
                let reply = match reply {
                    EncodedReply::Json(text) => {
                        let fields = crate::js_json_utf16::from_host(&text)?;
                        Reply::Json(match head {
                            Some((status, body)) => serde_json::json!({"status":status,"headers":fields,"body":body}),
                            None => fields,
                        })
                    }
                    EncodedReply::Bytes(bytes) => Reply::Bytes(bytes),
                    EncodedReply::Failure(text) => Reply::Failure(crate::js_json_utf16::from_host(&text)?),
                    EncodedReply::Unit => Reply::Json(Value::Null),
                };
                Ok((id, reply))
            })
            .collect::<serde_json::Result<Vec<_>>>()?;
        for (EffectId(id), reply) in replies {
            match reply {
                Reply::Json(value) => self.complete_json(id, value),
                Reply::Bytes(bytes) => self.complete_bytes(id, bytes),
                Reply::Failure(value) => self.fail(id, value),
            }
        }
        Ok(())
    }
}
