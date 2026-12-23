//! Sans-IO agent state. Carriers decode a completion batch and serialize one step.
mod abort;
mod around_detached;
mod assistant_events;
mod authorization;
mod call_config;
mod catalog;
mod compaction_cost;
mod compaction_plan;
mod compaction_prune;
mod compaction_replay;
mod context_wave;
mod continuation;
mod deep;
mod deep_prompts;
mod event_queue;
mod messages;
pub use messages::Messages;
mod failure_span;
mod history_log;
mod history_pairing;
mod history_surface;
pub mod host_executor;
pub mod host_plan;
mod injected;
mod lifecycle_hooks;
mod loop_guard;
mod maintenance_rounds;
mod memory;
mod model_assembly;
mod model_catalog;
mod model_dispatch;
mod model_maintenance;
mod model_modality;
mod model_output;
mod model_request_limit;
mod observation;
mod program;
mod protocol;
mod report;
pub mod team_decisions;
pub use report::transport::transport_attempt;
mod request_images;
mod request_projection;
mod request_retry;
mod request_trace;
mod run_end;
mod schedule;
mod session;
pub(crate) use session::{idle, release_plan};
mod step_budget;
mod structured_output;
pub use structured_output::ModelStage;
mod session_stream;
mod terminal_gate;
mod terminal_packet;
mod text;
mod token_budget;
mod tool_after;
mod tool_around_wave;
mod tool_batch;
mod tool_deadline;
mod tool_policy;
mod tool_policy_driver;
mod tool_post;
mod tool_result;
mod trace;
mod turn;
mod usage;
mod usage_policy;
mod wire;
mod work_clock;
use self::{schedule::ScheduledTools, turn::Round};
use crate::model::Message;
pub use around_detached::Detached;
pub use call_config::call_config_projection;
use catalog::{ToolCatalog, ToolSurface};
pub use deep::tool_schema as deep_tool_schema;
pub use deep::{clarification::tool_schema as user_input_tool_schema, question::ProgramQuestion};
pub use event_queue::RunEvents;
pub use failure_span::Diagnostic as FailureDiagnostic;
pub use protocol::{
    BatchCall, CompactionBackoff, CompactionStatus, CompactionTrigger, Completion, Config, Effect, EffectId, Event,
    Fault, HistoryEvent, ModelEnd, Outcome, ReasoningKind, Step, StepDecision, TextPhase, ToolCall, ToolId,
    ToolOutcome, ToolPreparation, ToolResult, ToolSettlement,
};
use protocol::{ModelFailure, Pending, Reason};
pub use session::{JsonHistory, JsonMemory, JsonSession, JsonTeamSessions, ManagedFault, MemberSession, SharedTeam};
pub use terminal_gate::{Decision as TerminalDecision, Hook as TerminalHook};
pub use tool_batch::{HostValueId, Mode as ToolMode, SlotId};
pub(crate) use wire::encoded_bytes;
pub use wire::{JsonRun, WireFault};

enum Phase {
    Ready,
    ModelInput(model_modality::StrictInput),
    Context { maintain: bool },
    BeforeStep(request_projection::InitialProjection),
    InspectPrompt(Box<lifecycle_hooks::work::Pending>),
    LifecycleStop(Box<lifecycle_hooks::stop::Pending>),
    Notifying(Box<lifecycle_hooks::notice::Pending>),
    ModelCheckpoint(model_dispatch::Admission),
    CaptureCatalog(Messages),
    ProgramContextCatalog { maintain: bool },
    ProgramContexts { maintain: bool, names: Vec<String> },
    Maintaining(model_maintenance::Continuation),
    Model(Box<Round>),
    ValidateOutput(Box<turn::PreparedReply>),
    Tools(Vec<ToolCall>),
    ScheduledTools(Box<ScheduledTools>),
    AfterToolBatch(Option<String>),
    TerminalGate(Box<terminal_gate::Gate>),
    RequestRetry(Box<request_retry::RetryRound>),
    Finished,
}

pub struct AgentRun {
    config: Config,
    deep: Option<Box<deep::Run>>,
    undisclosed_team_controls: bool,
    context: Option<Box<context_wave::ContextWave>>,
    history: Messages,
    team_memory: Option<crate::team::memory::Summary>,
    memory_prompt: Option<std::sync::Arc<Message>>,
    lifecycle_context: Vec<std::sync::Arc<Message>>,
    lifecycle: Option<Box<lifecycle_hooks::work::Run>>,
    pending_objective: bool,
    strict_input: model_modality::StrictInput,
    tool_catalog: ToolCatalog,
    tool_surface: ToolSurface,
    capture_request_catalog: bool,
    owned_signal: bool,
    resolve_program_contexts: bool,
    programs: Option<Box<program::Runtime>>,
    phase: Phase,
    next_id: u32,
    message_seed: Option<String>,
    message_sequence: u64,
    steps: u32,
    work_steps: u32,
    tool_calls: u32,
    tool_operations: report::OperationTally,
    hook_operations: report::OperationTally,
    model_stage: ModelStage,
    budget: step_budget::State,
    loop_guard: loop_guard::Guard,
    work_clock: Option<work_clock::Clock>,
    request_limit: Option<model_request_limit::Limit>,
    request_images: Option<request_images::Retention>,
    validate_output: bool,
    maintenance: Option<maintenance_rounds::Maintenance>,
    maintenance_receipt: Option<maintenance_rounds::Receipt>,
    memory_operations: report::OperationTally,
    approval_operations: report::OperationTally,
    approval_pending: bool,
    session_operations: bool,
    retries: request_retry::RetryCounts,
    usage: usage::Usage,
    usage_required: bool,
    token_stop: Option<token_budget::Stop>,
    report_reserve_reached: bool,
    pending_token_reminder: Option<String>,
    history_needs_pairing: bool,
    text: text::Text,
    tool_conclusion: Option<String>,
    pending: Vec<Pending>,
    recent_tool_results: Vec<String>,
    injected: injected::Queue,
}

impl AgentRun {
    pub fn new(mut config: Config) -> Result<Self, Fault> {
        let tools = std::mem::take(&mut config.tools);
        let catalog = Self::catalog(tools, (config.mode, config.user_input.is_some()))?;
        Self::with_catalog(config, catalog)
    }

    fn with_catalog(mut config: Config, tool_catalog: ToolCatalog) -> Result<Self, Fault> {
        if !config.valid() {
            return Err(Fault::InvalidConfig);
        }
        let history = std::mem::take(&mut config.history);
        let budget = step_budget::State::new(config.max_tool_calls);
        let model_stage = ModelStage::new(config.structured_output, !tool_catalog.is_empty());
        Ok(Self {
            deep: deep::Run::for_mode(config.mode),
            config,
            history: history.into(),
            undisclosed_team_controls: false,
            context: None,
            team_memory: None,
            memory_prompt: None,
            lifecycle_context: Vec::new(),
            lifecycle: None,
            pending_objective: false,
            strict_input: model_modality::StrictInput::default(),
            tool_catalog,
            tool_surface: ToolSurface::Direct,
            capture_request_catalog: false,
            owned_signal: false,
            resolve_program_contexts: false,
            programs: None,
            phase: Phase::Ready,
            next_id: 0,
            message_seed: None,
            message_sequence: 0,
            steps: 0,
            work_steps: 0,
            tool_calls: 0,
            tool_operations: report::OperationTally::default(),
            hook_operations: report::OperationTally::default(),
            model_stage,
            budget,
            loop_guard: loop_guard::Guard::new(loop_guard::Limits::default()),
            work_clock: None,
            request_limit: None,
            request_images: None,
            validate_output: false,
            maintenance: None,
            maintenance_receipt: None,
            memory_operations: report::OperationTally::default(),
            approval_operations: report::OperationTally::default(),
            approval_pending: false,
            session_operations: false,
            retries: request_retry::RetryCounts::default(),
            usage: usage::Usage::default(),
            usage_required: false,
            token_stop: None,
            report_reserve_reached: false,
            pending_token_reminder: None,
            history_needs_pairing: false,
            text: text::Text::default(),
            tool_conclusion: None,
            pending: Vec::new(),
            recent_tool_results: Vec::new(),
            injected: injected::Queue::default(),
        })
    }

    pub fn start(&mut self) -> Result<Step, Fault> {
        if !matches!(self.phase, Phase::Ready) {
            return Err(Fault::AlreadyStarted);
        }
        let mut step = Step::default();
        if self.config.emit_events {
            step.events.push(Event::TurnStart { turn: self.config.turn });
        }
        self.validate_modalities_or_start(&mut step)?;
        self.publish_with_notices(step)
    }

    pub fn resume(&mut self, completions: Vec<Completion>) -> Result<Step, Fault> {
        self.validate(&completions)?;
        let mut step = Step::default();
        if self.programs.is_some() && self.deliver_child_hooks(&mut step)? {
            return self.publish_with_notices(step);
        }
        if let Some(failure) = completions.iter().find_map(|reply| match reply {
            Completion::Failure {
                error,
                diagnostic,
                call_id,
                ..
            } => Some(failure_span::HostFailure {
                error: *error,
                diagnostic: diagnostic.clone(),
                tool: call_id.as_ref().map(|id| self.failed_tool(id)),
            }),
            _ => None,
        }) {
            self.record_hook(report::Status::Error);
            self.fail_host(&mut step, failure);
            return Ok(step);
        }
        let hook_status = match completions.as_slice() {
            [
                Completion::CheckpointModel { failure: Some(_), .. }
                | Completion::ToolCheckpoint { failure: Some(_), .. },
            ] => report::Status::Error,
            _ => report::Status::Success,
        };
        self.record_hook(hook_status);
        match self.phase {
            Phase::Tools(_) => self.tools(&mut step, completions)?,
            Phase::ScheduledTools(_) => self.continue_tools(&mut step, completions)?,
            _ => {
                let reply = completions.into_iter().next().ok_or(Fault::CompletionCount)?;
                self.resume_single(&mut step, reply)?;
            }
        }
        self.publish_with_notices(step)
    }

    fn resume_single(&mut self, step: &mut Step, reply: Completion) -> Result<(), Fault> {
        match (&self.phase, reply) {
            (Phase::ModelInput(_), Completion::ModelInputResolved { model, modalities, .. }) => {
                self.model_input_resolved(step, model, modalities)
            }
            (Phase::Context { maintain }, Completion::ContextResolved { id, reply }) => {
                self.accept_context(step, (id, reply), *maintain)
            }
            (Phase::ProgramContextCatalog { maintain }, Completion::ModelCatalogCaptured { id, snapshot }) => {
                self.context_catalog(step, (id, snapshot), *maintain)
            }
            (Phase::ProgramContexts { .. }, Completion::ProgramContextsResolved { replies, .. }) => {
                self.program_contexts(step, replies)
            }
            (Phase::CaptureCatalog(_), Completion::ModelCatalogCaptured { id, snapshot }) => {
                self.apply_model_catalog(step, id, snapshot)
            }
            (Phase::ModelCheckpoint(_), Completion::CheckpointModel { id, failure }) => {
                self.resolve_model_checkpoint(step, id, failure)
            }
            (Phase::Notifying(_), Completion::LifecycleAdmission { reply, .. }) => self.accept_notice(step, reply),
            (Phase::LifecycleStop(_), Completion::LifecycleAdmission { reply, .. }) => {
                self.lifecycle_stop_receipt(step, reply)
            }
            (Phase::InspectPrompt(_), Completion::LifecycleAdmission { reply, .. }) => {
                self.finish_prompt_wave(step, reply)
            }
            (Phase::BeforeStep(_), Completion::StepDecision { decision, events, .. }) => {
                self.record_maintenance(step, events);
                self.before_step(step, decision)
            }
            (Phase::Maintaining(_), Completion::MaintenanceComplete { failed, .. }) => {
                self.finish_maintenance(step, failed)
            }
            (
                Phase::Model(_),
                Completion::Model {
                    chunks,
                    eof,
                    sizes,
                    wait,
                    ..
                },
            ) => self.model(step, (chunks, sizes), (eof, wait)),
            (Phase::Model(_), Completion::ModelClosed { close, .. }) => self.model_closed(step, close),
            (Phase::ValidateOutput(_), Completion::OutputValidated { valid, .. }) => self.output_validated(step, valid),
            (Phase::RequestRetry(_), Completion::RetryDecision { decision, events, .. }) => {
                self.record_maintenance(step, events);
                self.retry_request(step, decision)
            }
            (Phase::AfterToolBatch(_), Completion::HookComplete { hook, .. }) => self.after_tool_hook(step, hook),
            (Phase::TerminalGate(_), Completion::TerminalDecision { decision, .. }) => {
                self.terminal_decision(step, decision)
            }
            _ => Err(Fault::CompletionKind),
        }
    }

    fn record_maintenance(&self, step: &mut Step, events: Vec<protocol::Maintenance>) {
        if self.config.emit_events {
            step.maintenance = events;
        }
    }

    fn record_hook(&mut self, status: report::Status) {
        if matches!(
            self.pending.as_slice(),
            [Pending::BeforeStep(_)
                | Pending::AfterToolBatch(_)
                | Pending::RequestError(_)
                | Pending::CheckpointModel(_)
                | Pending::CheckpointTool(..)
                | Pending::TerminalHook(_)]
        ) {
            self.hook_operations.record(status);
        }
    }

    fn validate(&self, completions: &[Completion]) -> Result<(), Fault> {
        if matches!(self.phase, Phase::Finished) {
            return Err(Fault::Finished);
        }
        if self.pending.len() != completions.len() || completions.is_empty() {
            return Err(Fault::CompletionCount);
        }
        for (effect, reply) in self.pending.iter().zip(completions) {
            if effect.id() != reply.id() {
                return Err(Fault::CompletionOrder);
            }
            if !effect.accepts(reply) {
                return Err(Fault::CompletionKind);
            }
        }
        Ok(())
    }

    fn publish(&mut self, step: Step) -> Step {
        self.pending = step.effects.iter().map(Pending::from_effect).collect();
        step
    }

    fn next_id(&mut self) -> Result<EffectId, Fault> {
        let id = EffectId(self.next_id);
        self.next_id = self.next_id.checked_add(1).ok_or(Fault::IdExhausted)?;
        Ok(id)
    }
}
