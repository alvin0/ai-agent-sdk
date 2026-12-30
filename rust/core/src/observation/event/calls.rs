//! Project typed dispatch and settlement receipts into child spans. No request,
//! argument, result, or error content is retained.
use super::{Moment, ObservationEvent, RunStatus, RuntimeSpan};
use crate::{
    model::{KnownStreamChunk, StreamChunk},
    run_engine::{
        Completion, Effect, EffectId, SlotId,
        agent::{Packet, Receipts},
    },
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// A call made by a run. Positions are one-based and local to the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallKind {
    /// A request to a model, including a retry.
    Model,
    /// A tool body started by the engine.
    Tool {
        /// Conversation turn.
        turn: u32,
        /// Agent step within this turn.
        step: u32,
    },
}

/// Typed facts on the opening and terminal events of a model or tool call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallSpan {
    /// Operation and, for tools, position in the conversation.
    pub kind: CallKind,
    /// Order in which calls started within the run.
    pub ordinal: u32,
    /// Absent until the terminal event.
    pub status: Option<RunStatus>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Model,
    Direct(EffectId),
    Parallel(SlotId),
}

struct Open {
    span: RuntimeSpan,
    terminal: String,
    facts: CallSpan,
}

/// Event and span IDs for a child operation. Both event IDs are reserved before publication.
pub struct CallIds {
    /// ID of the new span.
    pub span: String,
    /// ID of the opening event.
    pub start: String,
    /// ID of the terminal event.
    pub end: String,
}

/// Observation state for one run with child spans enabled.
pub struct CallSpans {
    parent: Value,
    ordinal: u32,
    sequence: u64,
    calls: BTreeMap<Key, Open>,
    ids: fn() -> Option<CallIds>,
    model: RunStatus,
}

impl CallSpans {
    /// Associate future children with the supplied run span.
    pub fn new(parent: &RuntimeSpan, ids: fn() -> Option<CallIds>) -> Self {
        Self {
            parent: parent.correlation.clone(),
            ordinal: 0,
            sequence: 1,
            calls: BTreeMap::new(),
            ids,
            model: RunStatus::Success,
        }
    }

    /// Begin spans in engine order before the host can poll a body.
    pub fn dispatch(&mut self, packet: &Packet, sample: &Moment) -> Vec<ObservationEvent> {
        let mut events = Vec::new();
        for effect in &packet.effects {
            let (key, kind) = match *effect {
                Effect::Model { .. } => {
                    // Normal EOF without a finish row is an implicit stop in model_finish.
                    self.model = RunStatus::Success;
                    (Key::Model, CallKind::Model)
                }
                Effect::ExecuteTool { id, turn, step, .. } => (Key::Direct(id), CallKind::Tool { turn, step }),
                Effect::StartTool { slot, turn, step, .. } => (Key::Parallel(slot), CallKind::Tool { turn, step }),
                _ => continue,
            };
            if let Some(event) = self.open(key, kind, sample) {
                events.push(event);
            }
        }
        events
    }

    fn open(&mut self, key: Key, kind: CallKind, sample: &Moment) -> Option<ObservationEvent> {
        let ids = (self.ids)()?;
        self.ordinal = self.ordinal.saturating_add(1);
        let facts = CallSpan {
            kind,
            ordinal: self.ordinal,
            status: None,
        };
        let name = match kind {
            CallKind::Model => "sdk.model.call",
            CallKind::Tool { .. } => "sdk.tool.call",
        };
        let span = RuntimeSpan {
            name,
            correlation: json!({
                "traceId": self.parent.get("traceId"), "spanId": ids.span,
                "parentSpanId": self.parent.get("spanId"), "runId": self.parent.get("runId"),
            }),
            started: sample.elapsed_ms,
        };
        let mut event = span.start(ids.start, sample)?;
        self.sequence = self.sequence.saturating_add(1);
        event.sequence = self.sequence;
        event.call = Some(facts);
        self.calls.insert(
            key,
            Open {
                span,
                terminal: ids.end,
                facts,
            },
        );
        Some(event)
    }

    /// Finish only the operations identified by these receipts.
    pub fn complete(&mut self, receipts: &Receipts) -> Vec<ObservationEvent> {
        let mut events = Vec::new();
        for reply in &receipts.replies {
            self.complete_reply(reply, &receipts.at, &mut events);
        }
        events
    }

    fn complete_reply(&mut self, reply: &Completion, at: &Moment, events: &mut Vec<ObservationEvent>) {
        if let Completion::ToolsSettled { results, .. } = reply {
            for item in results {
                let (slot, success) = item.observed();
                events.extend(self.end(Key::Parallel(slot), status(success), at));
            }
        } else if let Some((key, outcome)) = self.terminal(reply) {
            events.extend(self.end(key, outcome, at));
        }
    }

    fn terminal(&mut self, reply: &Completion) -> Option<(Key, RunStatus)> {
        match reply {
            Completion::Model { chunks, eof, .. } => {
                if let Some(status) = chunks.iter().rev().find_map(model_status) {
                    self.model = status;
                }
                eof.then_some((Key::Model, self.model))
            }
            Completion::ModelClosed { .. } => Some((Key::Model, RunStatus::Error)),
            Completion::Tool { id, result } => Some((Key::Direct(*id), status(result.observed_success()))),
            _ => None,
        }
    }

    fn end(&mut self, key: Key, status: RunStatus, sample: &Moment) -> Option<ObservationEvent> {
        let Open {
            span,
            terminal,
            mut facts,
        } = self.calls.remove(&key)?;
        facts.status = Some(status);
        let mut event = span.prepare(terminal, sample, Some(span.terminal(status, sample)))?;
        self.sequence = self.sequence.saturating_add(1);
        event.sequence = self.sequence;
        event.call = Some(facts);
        Some(event)
    }

    /// Close unfinished calls on interruption, then return the position of the enclosing terminal event.
    pub fn finish(mut self, sample: &Moment) -> (Vec<ObservationEvent>, u64) {
        let mut keys: Vec<_> = self.calls.iter().map(|(key, row)| (row.facts.ordinal, *key)).collect();
        keys.sort_unstable();
        let events = keys
            .into_iter()
            .filter_map(|(_, key)| self.end(key, RunStatus::Aborted, sample))
            .collect();
        (events, self.sequence.saturating_add(1))
    }
}

fn status(success: bool) -> RunStatus {
    if success { RunStatus::Success } else { RunStatus::Error }
}

fn model_status(chunk: &StreamChunk) -> Option<RunStatus> {
    let StreamChunk::Known(KnownStreamChunk::Finish { reason, .. }) = chunk else {
        return None;
    };
    Some(match reason.kind.as_str() {
        "error" => RunStatus::Error,
        "aborted" => RunStatus::Aborted,
        _ => RunStatus::Success,
    })
}
