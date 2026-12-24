//! What a model stream delivered around its interruption.
use super::{Round, chunk::decode_chunk, model_reply::model_finish};
use crate::{
    model::{KnownStreamChunk, StreamChunk},
    run_engine::{AgentRun, CallEnd, Fault, Phase, Step},
};
use serde::Deserialize;
use serde_json::Value;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct StreamTail {
    /// Chunks that the host had read, but not yet handed over.
    #[serde(default)]
    unread: Vec<Value>,
    /// The reply to the read that the interruption left open.
    late: Option<Value>,
    /// The stream ended by itself, without a finish chunk.
    #[serde(default)]
    ended: bool,
}

impl AgentRun {
    /// The interruption came after the unread chunks. The late one arrived too
    /// late for the conversation, but its evidence belongs to the call.
    pub(in crate::run_engine) fn read_tail(&mut self, tail: StreamTail, step: &mut Step) -> Result<CallEnd, Fault> {
        let Phase::Model(round) = &mut self.phase else {
            return Ok(CallEnd::CLOSED);
        };
        let decode = |raw: Value| decode_chunk(&raw.to_string());
        let unread = tail.unread.into_iter().map(decode).collect();
        round.apply((unread, Vec::new()), step, self.config.emit_events)?;
        round.end_call(tail.late.map(decode), tail.ended)
    }
}

impl Round {
    fn end_call(&mut self, late: Option<StreamChunk>, ended: bool) -> Result<CallEnd, Fault> {
        let mut last = self.finish.clone();
        match late {
            Some(StreamChunk::Known(KnownStreamChunk::Usage { usage, .. })) => self.usage = Some(*usage),
            Some(StreamChunk::Known(KnownStreamChunk::Finish { reason, .. })) => last = Some(reason),
            _ => (),
        }
        let Some(reason) = last else {
            return Ok(if ended { CallEnd::Silent } else { CallEnd::CLOSED });
        };
        let (reason, failure) = model_finish(Some(reason), None)?;
        Ok(CallEnd::Closed {
            finish: Some(reason.kind),
            failure,
        })
    }
}
