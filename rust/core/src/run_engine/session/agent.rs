//! Typed resident session. The host performs each packet's effects, then returns receipts.
//! Construction and transitions use the same functions as the wire carrier.
mod definition;
mod error;
mod output;
mod views;

use super::{
    AbortStep, Input, JsonSession, ModelTiming, Resume, RunEvents, SessionConfig, Stamp, Start, ToolRegistration,
    TraceDetails, publication,
};
use crate::{
    model::Message,
    run_engine::{Completion, Effect},
};
use std::sync::Arc;

pub(in crate::run_engine) use definition::DEFAULT_PARALLEL;
pub use definition::{Definition, Limits, ToolSchema};
pub use error::Error;
pub use output::{EndReason, Event, Report, Response, Usage};
pub use views::{Content, Role};

/// A paired wall-clock and monotonic sample from the same host.
#[derive(Clone, Debug)]
pub struct Moment {
    /// Time in UTC, formatted for the run report.
    pub at: String,
    /// Elapsed milliseconds since a stable host origin.
    pub elapsed_ms: f64,
}

impl From<Moment> for Stamp {
    fn from(sample: Moment) -> Self {
        Self {
            at: sample.at,
            monotonic_ms: sample.elapsed_ms,
            work: None,
        }
    }
}

/// Input to a fresh run. Identity and timestamps come from the host.
pub struct RunInput {
    /// Application prompt.
    pub text: String,
    /// Unique run identity.
    pub run_id: String,
    /// Trace identity.
    pub trace_id: String,
    /// Nonzero 16-digit hexadecimal span ID.
    pub span_id: String,
    /// Beginning of the run.
    pub started: Moment,
    /// Deliver public events along with each group of effects.
    pub stream: bool,
}

/// Host timing for a terminal model receipt.
pub struct CallTiming {
    /// Call identity local to the host.
    pub id: String,
    /// Correlation with the call's span.
    pub span_id: String,
    /// Time of dispatch.
    pub started: Moment,
    /// Delay to the first output, if known.
    pub first_output_ms: Option<f64>,
}

/// One ordered batch of completions for an engine step.
pub struct Receipts {
    /// The effects that finished.
    pub replies: Vec<Completion>,
    /// Timing only when a model stream ended or was closed.
    pub model: Option<CallTiming>,
    /// Time of completion.
    pub at: Moment,
}

impl From<Receipts> for Resume {
    fn from(receipts: Receipts) -> Self {
        let stamp = Stamp::from(receipts.at);
        Self {
            model_timing: receipts.model.map(|call| ModelTiming {
                transport: None,
                model_call_id: call.id,
                span_id: call.span_id,
                started: call.started.into(),
                ended: stamp.clone(),
                first_output_ms: call.first_output_ms,
            }),
            stamp,
            replies: receipts.replies,
            ..Self::default()
        }
    }
}

/// An owned publication. Deliver events before performing the next work.
pub struct Packet {
    /// Dispatch in engine order.
    pub effects: Vec<Effect>,
    /// Events for this step only.
    pub events: Vec<Event>,
    /// Delay before the next model timer receipt is due.
    pub model_wait_ms: Option<f64>,
    /// Set once, on the last packet.
    pub end: Option<Result<Response, Error>>,
}

/// A single-owner state machine. History survives runs and interruptions.
pub struct Session {
    state: JsonSession,
    boundary: usize,
}

impl Session {
    /// Validate a definition and initialize its journal.
    pub fn open(definition: &Definition, now: Moment) -> Result<Self, Error> {
        Ok(Self {
            state: definition.create(now.at)?,
            boundary: 0,
        })
    }

    /// The committed conversation, without transient prompt projections.
    pub fn history(&self) -> &[Arc<Message>] {
        self.state
            .active
            .as_ref()
            .map_or(&self.state.history, |a| &a.run.history)
    }

    /// Begin a run after the preceding one has settled.
    pub fn start(&mut self, input: RunInput) -> Result<Packet, Error> {
        self.state.check_admission()?;
        self.boundary = self.state.history.len();
        let queue = input.stream.then(RunEvents::typed);
        let command = Start {
            run_id: input.run_id,
            trace_id: input.trace_id,
            span_id: Some(input.span_id),
            stamp: input.started.into(),
            input: Some(Input::Text(input.text)),
            trace_details: TraceDetails::typed(),
            ..Start::default()
        };
        let packet = self.state.start_run(command, queue, publication::owned)?;
        Ok(self.attach_history(packet))
    }

    /// Advance with exactly the receipts requested by the previous packet.
    pub fn resume(&mut self, receipts: Receipts) -> Result<Packet, Error> {
        let packet = self
            .state
            .advance(receipts.into(), false, |packet, _| publication::owned(packet))?;
        Ok(self.attach_history(packet))
    }

    /// Interrupt an active run, committing any partial assistant message.
    pub fn abort(&mut self, now: Moment, reason: String) -> Result<Packet, Error> {
        let input = AbortStep {
            stamp: now.into(),
            message: Some(reason),
            performed: true,
            ..AbortStep::default()
        };
        let packet = self.state.interrupt(input, publication::owned)?;
        Ok(self.attach_history(packet))
    }

    fn attach_history(&self, mut packet: Packet) -> Packet {
        if let Some(Ok(response)) = &mut packet.end {
            response.messages = self.history().iter().skip(self.boundary).cloned().collect();
        }
        packet
    }
}

#[cfg(test)]
mod tests;
