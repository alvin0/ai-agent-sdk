//! Typed resident session. The host performs each packet's effects, then returns receipts.
//! Construction and transitions use the same functions as the wire carrier.
mod budgets;
pub mod controls;
pub mod programs;
pub use super::TerminalRecoveryContext;
pub use budgets::ToolBudget;
/// Session closure and reset receipts.
pub mod ending;
mod hook_events;
pub use hook_events::HookEvents;
mod frame;
pub use frame::{HookEntry, HookFrame, HookSnapshot};
mod callbacks;
pub use callbacks::pending;
mod turn_hooks;
pub use turn_hooks::{TurnEndContext, TurnEndDecision};
/// How to treat a failed callback. Defaults to ignoring its result.
pub type HookFailurePolicy = crate::run_engine::lifecycle_hooks::OnFailure;
pub use crate::run_engine::lifecycle_hooks::data::*;
pub use crate::run_engine::lifecycle_hooks::typed::{
    Hook, HookBatch, HookCall, HookDecision, HookEvent, HookInput, HookOutput, HookReply, HookTicket,
};
mod chunk;
mod compaction;
pub mod context;
pub use compaction::{Compaction, resolve_compaction_config};
mod document;
mod inputs;
mod projection;
mod user;
pub use super::compaction::{CompactionEvent, CompactionStep};
pub use document::{Document, DocumentSource};
pub use projection::{InputModality, InputPolicy};
pub use user::{DirectEntry, MessageSource, UserInput, UserMessage};
/// What the host should perform next during foreground maintenance.
pub type CompactionAction = crate::run_engine::maintenance_rounds::Next;
pub use super::compaction::{Compacted, Maintenance, Summarizing, SummaryAction, SummaryHook, SummaryRead};
pub use super::compaction::{CompactionDecision, JournalLoan, select_compactable_prefix};
pub use crate::run_engine::continuation::InvocationId;
pub use callbacks::{
    Approval, ApprovalAnswer, BatchItem, BeforeStep, Callback, Callbacks, Interception, StepAction, ToolDecision,
    ToolReview,
};
pub use callbacks::{
    ArgumentAccess, DenialNotice, DenialSource, PermissionDecision, PermissionDenied, PermissionRequest,
    PermissionReview,
};
pub use callbacks::{InterceptorProfile, NextReview, PostToolDecision, PostToolReview, ResultReview};
mod definition;
mod format;
pub mod sources;
pub use format::OutputFormat;
/// The decoding bound for validated answers and Response::output.
pub use serde::de::DeserializeOwned;
mod generation;
mod image;
pub use image::{Image, ImageDetail, ImageSource};
mod error;
mod estimation;
pub use estimation::{EstimateUsage, UsageEstimationReport, UsageSettings};
pub(crate) mod options;
mod output;
mod ports;
mod replay;
pub use replay::{ReasoningBlock, ReplayBlock, ReplayState};
mod snapshot;
mod store;
mod target;
pub use store::{MemorySnapshot, MemoryWrite, StoreCall, StoreFailure, StoreOperation, StoreOptions, StoredMemory};
pub(in crate::run_engine) mod tokens;
mod tools;
pub(in crate::run_engine) use tools::local_outcome;
mod views;

use super::{
    AbortStep, JsonSession, ModelTiming, Resume, RunEvents, SessionConfig, Stamp, Start, ToolRegistration, publication,
};
use crate::{
    model::Message,
    run_engine::{Completion, Effect},
};
use std::sync::Arc;

pub use crate::run_engine::protocol::RetryDecision;
pub use crate::run_engine::report::{
    Coverage,
    transport::{AttemptLog, AttemptUsage},
};
pub use crate::run_engine::step_budget::{Budget, ToolBudgetPolicy};
/// Loop guard thresholds. By default warnings do not stop the turn.
pub type GuardLimits = crate::run_engine::loop_guard::Limits;
pub use crate::run_engine::protocol::BudgetTrigger;
pub use crate::run_engine::report::LedgerLimits;
pub use chunk::{Chunk, Finish, ModelPoll};
pub(in crate::run_engine) use definition::DEFAULT_PARALLEL;
pub use definition::{Definition, Limits, ToolSchema};
pub use error::{Error, TeamError};
pub(in crate::run_engine::session) use generation::RequestSettings;
pub use generation::{
    ImageBackground, ImageFormat, ImageGeneration, ImageQuality, ImageSize, NativeTool, NativeToolName,
    ProviderOptions, SearchContent, SearchSize, WebSearch, WebSearchLocation,
};
pub use options::SessionOptions;
pub use output::{End, EndReason, Event, HookMessageEvent, Report, Response};
pub use ports::{Cancel, Clock, Model, ModelRequest, ModelStream, Random, RequestTemplate, ToolChoice, model_stream};
pub use snapshot::SessionSnapshot;
pub use tokens::Usage;
pub use tools::{FunctionTool, PreparedTool, Tool, ToolContext, ToolLogger, tool};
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
            work: Some(crate::run_engine::work_clock::Sample::at(sample.elapsed_ms)),
        }
    }
}

pub use inputs::RunInput;

/// Host timing for a terminal model receipt.
pub struct CallTiming {
    /// Provider observations attached at dispatch.
    pub attempts: AttemptLog,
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
    /// Estimate for one model call. Absent for ordinary receipts.
    pub estimate: Option<Box<(String, Option<Usage>)>>,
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
        match chunk {
            Chunk::UsageProgress(usage) => self.attempts.stream(*usage, true, &self.started),
            Chunk::Usage(usage) => self.attempts.stream(*usage, false, &self.started),
            _ => {}
        }
        if self.first_output_ms.is_none() && crate::runtime::policy::call_output(chunk.kind()) {
            let start = self.started.elapsed_ms;
            self.first_output_ms = Some(crate::runtime::policy::call_first_output_ms(start, now, now - start));
        }
    }

    pub(in crate::run_engine::session) fn end(self, ended: Stamp) -> ModelTiming {
        ModelTiming {
            transport: self.attempts.transport(&self.id, &ended),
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
            estimated_usage: receipts.estimate.map(|value| estimation::estimated(*value)),
            ..Self::default()
        }
    }
}

/// An owned publication. Deliver events before performing the next work.
pub struct Packet {
    /// Context and timing for a single application callback. Absent for regular model and tool work.
    pub hook: Option<Box<HookFrame>>,
    /// A local estimate due before this model result is admitted. Usually absent.
    pub estimate_usage: Option<Box<EstimateUsage>>,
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
    pub(in crate::run_engine::session) fn attach_projection(&mut self, session: &JsonSession) {
        use crate::memory::archive::Projection;
        let mode = session.config.hooks.projection;
        if mode == Projection::Disabled {
            return;
        }
        for effect in &mut self.effects {
            if let Effect::BeforeStep { projection, .. } = effect {
                *projection = Some(Arc::new(session.log.projection_input(mode == Projection::Archive)));
            }
        }
    }

    pub(super) fn cancelled(&mut self, reason: String) {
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
    programs: Option<Box<crate::run_engine::program::Config>>,
    request_settings: RequestSettings,
    agent_id: String,
    session_id: Option<String>,
    pub(in crate::run_engine::session) state: JsonSession,
    pub(in crate::run_engine::session) boundary: usize,
    last_report: Option<Arc<Report>>,
    closed: bool,
    instruction_units: usize,
    hook_message_events: bool,
}

impl Session {
    /// Validate a definition and initialize its journal.
    pub fn open(definition: &Definition, now: Moment) -> Result<Self, Error> {
        Self::initialize(definition, now, None, None)
    }

    /// Use an existing journal and its storage limits. Capture the first objective as for a fresh session.
    pub fn with_history(
        definition: &Definition,
        now: Moment,
        history: crate::run_engine::History,
    ) -> Result<Self, Error> {
        Self::initialize(definition, now, None, Some(history))
    }

    /// Consume the conversation and return the committed journal without the session's memory.
    pub fn into_history(self) -> crate::run_engine::History {
        crate::run_engine::History(*self.state.log)
    }

    /// Journal and request substitutions since open or restore. None without a retention policy.
    pub fn image_retention_stats(&self) -> Result<Option<crate::run_engine::retention::ImageRetentionSnapshot>, Error> {
        Ok(self.state.log.image_stats()?)
    }

    /// All committed entries, including rows no longer visible in the current projection.
    pub fn history_entries(&self) -> impl DoubleEndedIterator<Item = &crate::run_engine::HistoryEntry> {
        self.state.log.views()
    }

    /// Current projection, in model order, with each message's durable sequence number.
    pub fn history_surface(&self) -> impl DoubleEndedIterator<Item = crate::run_engine::HistorySurfaceNode<'_>> {
        self.state.log.surface()
    }

    /// Number of replacements committed in the journal. A new conversation starts at zero.
    pub fn history_generation(&self) -> u32 {
        self.state.log.generation()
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
        self.start_with_signal(input, None)
    }

    /// Preserve a cancellation that happened before dispatch.
    pub fn start_with_signal(&mut self, input: RunInput, reason: Option<&str>) -> Result<Packet, Error> {
        self.start_configured(input, reason, (self.request_settings, None))
    }

    /// Admit a request using the template's output format and an optional host validator.
    pub fn start_request(
        &mut self,
        input: RunInput,
        reason: Option<&str>,
        output: (&RequestTemplate, bool),
    ) -> Result<Packet, Error> {
        let mut settings = self.request_settings;
        settings.structured = output.0.structured();
        settings.validate = output.1;
        settings.strict = output.0.strict();
        self.start_configured(input, reason, (settings, output.0.target.clone()))
    }

    fn start_configured(
        &mut self,
        input: RunInput,
        reason: Option<&str>,
        (settings, route): (RequestSettings, Option<super::commands::Route>),
    ) -> Result<Packet, Error> {
        self.check_open()?;
        self.boundary = self.state.history.len();
        let queue = input.stream.then(RunEvents::typed);
        let mut command = Start::typed(input, reason, settings);
        command.route = route;
        command.programs = self.programs.as_deref().cloned();
        command.trace_details.hook_message_events = self.hook_message_events;
        if self.state.lifecycle.is_some() {
            let id = self.lifecycle_id();
            let source = super::lifecycle::instruction_id(&self.agent_id, self.instruction_units).map(str::to_owned);
            command.lifecycle = Some(super::lifecycle::Identity::typed(id.to_owned(), source));
        }
        let mut packet = self.state.start_run(command, queue, publication::owned)?;
        if let Some(reason) = reason {
            packet.cancelled(reason.to_owned());
        }
        Ok(self.attach_history(packet))
    }

    /// Advance with exactly the receipts requested by the previous packet.
    pub fn resume(&mut self, receipts: Receipts) -> Result<Packet, Error> {
        let input = self.state.typed_input(receipts)?;
        let packet = self
            .state
            .advance(input, false, |packet, _| publication::owned(packet))?;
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
        let (events, timing) = self.state.interrupt_summary(model, &now, &reason)?;
        let input = AbortStep::typed(now, reason.clone(), (timing, performed));
        let mut packet = self.state.interrupt(input, publication::owned)?;
        packet.events.splice(..0, events);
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
        packet.attach_projection(&self.state);
        packet.attach_messages(self.history(), self.boundary);
        packet
    }
}

#[cfg(test)]
mod tests;
