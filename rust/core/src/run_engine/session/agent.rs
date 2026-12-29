//! Typed resident session. The host performs each packet's effects, then returns receipts.
//! Construction and transitions use the same functions as the wire carrier.
mod callbacks;
mod chunk;
pub use super::compaction::{Compacted, Summarizing};
pub use callbacks::{
    Approval, ApprovalAnswer, BatchItem, BeforeStep, Callback, Callbacks, Interception, StepAction, ToolDecision,
    ToolReview,
};
mod definition;
mod error;
pub(crate) mod options;
mod output;
mod ports;
mod snapshot;
mod store;
pub use store::{MemorySnapshot, MemoryWrite, StoreCall, StoreFailure, StoreOperation, StoreOptions, StoredMemory};
mod tools;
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

pub use crate::run_engine::protocol::RetryDecision;
pub use crate::run_engine::step_budget::Budget;
pub use chunk::{Chunk, Finish, ModelPoll};
pub(in crate::run_engine) use definition::DEFAULT_PARALLEL;
pub use definition::{Definition, Limits, ToolSchema};
pub use error::Error;
pub use options::SessionOptions;
pub use output::{End, EndReason, Event, Report, Response, Usage};
pub use ports::{
    Cancel, Clock, Model, ModelRequest, ModelStream, OutputFormat, Random, RequestTemplate, ToolChoice, model_stream,
};
pub use snapshot::SessionSnapshot;
pub use tools::{FunctionTool, PreparedTool, Tool, ToolContext, tool};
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

impl CallTiming {
    /// Capture the first provider output at the supplied monotonic time.
    pub fn observe(&mut self, chunk: &Chunk, now: f64) {
        if self.first_output_ms.is_none() && crate::runtime::policy::call_output(chunk.kind()) {
            let start = self.started.elapsed_ms;
            self.first_output_ms = Some(crate::runtime::policy::call_first_output_ms(start, now, now - start));
        }
    }

    fn end(self, ended: Stamp) -> ModelTiming {
        ModelTiming {
            transport: None,
            model_call_id: self.id,
            span_id: self.span_id,
            started: self.started.into(),
            ended,
            first_output_ms: self.first_output_ms,
        }
    }
}

impl From<Receipts> for Resume {
    fn from(receipts: Receipts) -> Self {
        let stamp = Stamp::from(receipts.at);
        Self {
            model_timing: receipts.model.map(|call| call.end(stamp.clone())),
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
    pub end: Option<End>,
}

impl Packet {
    fn cancelled(&mut self, reason: String) {
        if let Some(End {
            result: Err(Error::Cancelled { reason: cause }),
            ..
        }) = &mut self.end
        {
            *cause = reason;
        }
    }
}

/// A single-owner state machine. History survives runs and interruptions.
pub struct Session {
    agent_id: String,
    state: JsonSession,
    boundary: usize,
    last_report: Option<Arc<Report>>,
}

impl Session {
    /// Validate a definition and initialize its journal.
    pub fn open(definition: &Definition, now: Moment) -> Result<Self, Error> {
        Self::initialize(definition, now, None)
    }

    /// The committed conversation, without transient prompt projections.
    pub fn history(&self) -> &[Arc<Message>] {
        self.state
            .active
            .as_ref()
            .map_or(&self.state.history, |a| &a.run.history)
    }

    /// Select a compactable prefix for an exclusive manual operation.
    pub fn begin_compaction(
        &mut self,
        template: &RequestTemplate,
        id: String,
        now: Moment,
    ) -> Result<Option<(ModelRequest, Summarizing<'_>)>, Error> {
        self.state.manual_summary(template, id, now)
    }

    /// Begin a run after the preceding one has settled.
    pub fn start(&mut self, input: RunInput) -> Result<Packet, Error> {
        self.start_with_signal(input, None)
    }

    /// Preserve a cancellation that happened before dispatch.
    pub fn start_with_signal(&mut self, input: RunInput, reason: Option<&str>) -> Result<Packet, Error> {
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
            aborted: reason.map(|_| super::commands::CutOff { code: None }),
            ..Start::default()
        };
        let mut packet = self.state.start_run(command, queue, publication::owned)?;
        if let Some(reason) = reason {
            packet.cancelled(reason.to_owned());
        }
        Ok(self.attach_history(packet))
    }

    /// Advance with exactly the receipts requested by the previous packet.
    pub fn resume(&mut self, receipts: Receipts) -> Result<Packet, Error> {
        if let Some(call) = &receipts.model
            && let Some(budget) = self
                .state
                .active
                .as_mut()
                .and_then(|active| active.run.budget.tokens.as_mut())
        {
            budget.begin_charge(&call.id);
        }
        let packet = self
            .state
            .advance(receipts.into(), false, |packet, _| publication::owned(packet))?;
        Ok(self.attach_history(packet))
    }

    /// Interrupt an active run, committing any partial assistant message.
    pub fn abort(&mut self, now: Moment, reason: String) -> Result<Packet, Error> {
        self.interrupt(now, reason, None)
    }

    /// Include timing when the host has already dispatched a model call.
    pub fn interrupt(&mut self, now: Moment, reason: String, model: Option<CallTiming>) -> Result<Packet, Error> {
        self.stop(now, reason, (model, true))
    }

    /// Interrupt with the dispatch state of the outstanding host work.
    pub fn stop(
        &mut self,
        now: Moment,
        reason: String,
        (model, performed): (Option<CallTiming>, bool),
    ) -> Result<Packet, Error> {
        let stamp: Stamp = now.into();
        let input = AbortStep {
            model_timing: model.map(|call| call.end(stamp.clone())),
            stamp,
            message: Some(reason.clone()),
            performed,
            ..AbortStep::default()
        };
        let mut packet = self.state.interrupt(input, publication::owned)?;
        packet.cancelled(reason);
        Ok(self.attach_history(packet))
    }

    /// Accounting for the most recently settled run, including interruptions.
    pub fn last_report(&self) -> Option<&Report> {
        self.last_report.as_deref()
    }

    fn attach_history(&mut self, mut packet: Packet) -> Packet {
        if let Some(end) = &packet.end {
            self.last_report = Some(end.report.clone());
        }
        if let Some(Ok(response)) = packet.end.as_mut().map(|end| &mut end.result) {
            response.messages = self.history().iter().skip(self.boundary).cloned().collect();
        }
        packet
    }
}

#[cfg(test)]
mod tests;
