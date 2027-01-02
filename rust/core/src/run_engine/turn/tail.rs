//! What a model stream delivered around its interruption.
use super::{Round, chunk::decode_chunk, model_reply::model_finish};
use crate::run_engine::abort_moment::Delivered;
use crate::{
    model::{FinishReason, StreamChunk},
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

impl StreamTail {
    pub(in crate::run_engine) fn ended() -> Self {
        Self {
            ended: true,
            ..Self::default()
        }
    }

    /// A direct cursor can read ahead of the consumer. Only one additional read can be in
    /// flight in the adapter loop. It contributes accounting evidence but no events.
    pub(in crate::run_engine) fn at_delivery(mut self, event: Option<Delivered>, run: &AgentRun) -> Self {
        // A delta published with the opening already used the first read.
        let sent = matches!(&run.phase, Phase::Model(round) if round.last_text.is_some());
        let allowed = usize::from(event != Some(Delivered::StepStart) || !sent);
        if matches!(event, Some(Delivered::StepStart | Delivered::TextDelta)) && self.unread.len() > allowed {
            self.late = self.unread.drain(allowed..).next();
            self.ended = false;
        }
        self
    }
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
        if let Some(chunk) = late {
            self.refuse(chunk);
        }
        let last = self.refused.finish.as_ref().or(self.finish.as_ref());
        if last.is_none() && ended {
            return Ok(CallEnd::Silent);
        }
        interrupted_call(last, ended)
    }
}

/// The end of a call that the engine closed, perhaps after its finish chunk.
pub(super) fn closed_call(last: Option<&FinishReason>) -> Result<CallEnd, Fault> {
    interrupted_call(last, false)
}

fn interrupted_call(last: Option<&FinishReason>, exhausted: bool) -> Result<CallEnd, Fault> {
    let Some(reason) = last else {
        return Ok(CallEnd::CLOSED);
    };
    let (reason, failure) = model_finish(Some(reason.clone()), None)?;
    Ok(CallEnd::Closed {
        exhausted,
        finish: Some(reason.kind),
        failure,
    })
}
