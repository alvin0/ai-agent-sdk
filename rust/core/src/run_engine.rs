//! Sans-IO agent state. Carriers decode a completion batch and serialize one step.
mod abort;

// The policies also serve JS bindings and accept safe integer facts. Only
// narrow an actual string or buffer index, never a caller's capacity.
fn option_number(value: u64) -> f64 {
    serde_json::Number::from(value).as_f64().unwrap_or(f64::NAN)
}

pub(crate) mod abort_moment;
mod arguments;
mod assistant_events;
mod authorization;
mod call_config;
mod catalog;
mod compaction_cost;
mod compaction_plan;
pub(crate) mod compaction_prune;
pub(crate) mod compaction_replay;
mod context_wave;
mod continuation;
mod deep;
mod deep_prompts;
pub mod estimate;
mod event_queue;
mod exchange;
pub mod execution;
mod messages;
pub use messages::Messages;
mod failure_span;
mod final_answer;
mod history_log;
pub use history_log::{Checkpoint as HistorySnapshot, History, HistoryEntry, HistorySurfaceNode, HistoryWrite};
pub use history_log::{project_history_surface, project_messages};
pub use history_surface::{
    Append as HistoryAppend, Operation as SurfaceOp, Replacement as HistoryReplacement, Sequence as HistorySequence,
};
pub(crate) mod history_pairing;
pub use history_pairing::normalize_tool_pairing;
mod history_surface;
mod hook_count;
pub(crate) mod hook_port;
pub mod host_executor;
pub mod host_plan;
pub mod image_text;
mod injected;
mod lifecycle_hooks;
mod listening;
mod loop_guard;
mod maintenance_rounds;
mod memory;
pub(crate) mod message_id;
mod model_assembly;
mod model_catalog;
mod model_dispatch;
mod model_maintenance;
mod model_modality;
mod model_output;
mod model_request_limit;
mod observation;
pub(crate) mod program;
mod protocol;
mod report;
pub mod team_decisions;
pub use report::{Status as AttemptStatus, transport::transport_attempt};
mod request_images;
mod request_projection;
mod request_retry;
mod request_trace;
pub mod retention;
mod run_end;
mod schedule;
mod session;
#[doc(hidden)]
pub mod settlement;
#[doc(hidden)]
pub mod stage_request;
mod step_budget;
pub(crate) mod store_call;
mod structured_output;
pub use structured_output::ModelStage;
mod session_stream;
mod terminal_gate;
mod terminal_packet;
mod text;
mod thrown;
pub(crate) mod token_budget;
mod tool_after;
mod tool_around;
mod tool_batch;
mod tool_deadline;
mod tool_policy;
mod tool_policy_driver;
mod tool_post;
mod tool_result;
pub use protocol::ToolFailure as ToolErrorModelInput;
pub use tool_result::rendering::{
    ToolError, ToolErrorRendering, ToolRendering, render_tool_error, tool_error_disposition, tool_failure,
};
mod trace;
mod turn;
mod usage;
/// Counter validation and usage evidence for custom providers and reports.
pub mod usage_api;
mod usage_policy;
mod wire;
mod work_clock;
use self::{schedule::ScheduledTools, turn::Round};
use crate::model::Message;
pub use call_config::call_config_projection;
use catalog::{ToolCatalog, ToolSurface};
pub use deep::tool_schema as deep_tool_schema;
pub use deep::{clarification::tool_schema as user_input_tool_schema, question::control_arguments};
pub use event_queue::RunEvents;
pub use failure_span::Diagnostic as FailureDiagnostic;
pub use protocol::ModelFailure;
pub use protocol::{
    BatchCall, CallEnd, CompactionBackoff, CompactionStatus, CompactionTrigger, Completion, Config, Effect, EffectId,
    EndRecord, Event, Fault, HistoryEvent, ModelEnd, Outcome, ReasoningKind, Step, StepDecision, SummaryRecord,
    TextPhase, ToolCall, ToolId, ToolOutcome, ToolPreparation, ToolResult, ToolSettlement,
};
use protocol::{BrokeOff, Pending, Reason};
pub use session::{
    ControlTicket, JsonHistory, JsonMemory, JsonSession, JsonTeamSessions, ManagedFault, MemberSession, SharedTeam,
};
pub use session::{agent, resident};
pub use terminal_gate::{Decision as TerminalDecision, Hook as TerminalHook};
pub use tool_around::{body_result, late_body_result};
pub use tool_batch::{HostValueId, Mode as ToolMode, SlotId};
pub(crate) use wire::encoded_bytes;
pub use wire::{JsonRun, WireFault};

enum Phase {
    Ready,
    ModelInput(model_modality::StrictInput),
    Context,
    BeforeStep(request_projection::InitialProjection),
    InspectPrompt(Box<lifecycle_hooks::work::Pending>),
    LifecycleStop(Box<lifecycle_hooks::stop::Pending>),
    Notifying(Box<lifecycle_hooks::notice::Pending>),
    ModelCheckpoint(model_dispatch::Admission),
    CaptureCatalog(Messages),
    ProgramContextCatalog,
    ProgramContexts {
        names: Vec<String>,
    },
    Maintaining(model_maintenance::Continuation),
    Model(Box<Round>),
    ValidateOutput(Box<turn::PreparedReply>),
    /// The caller decides whether an answer needs its word, and then whether it has it.
    FinalPrompt(Reason),
    FinalConfirmed(Reason),
    Tools(Vec<ToolCall>),
    ScheduledTools(Box<ScheduledTools>),
    AfterToolBatch(Option<String>),
    TerminalGate(Box<terminal_gate::Gate>),
    TeamInput(injected::Door),
    Listening(listening::Moment),
    RequestRetry(Box<request_retry::RetryRound>),
    Finished,
}

pub struct AgentRun {
    config: Config,
    deep: Option<Box<deep::Run>>,
    /// The last requests that confirm an answer.
    confirmation: Option<Box<deep::finalization::Window>>,
    team_controls: crate::team::managed_catalog::Offer,
    context: Option<Box<context_wave::ContextWave>>,
    history: Messages,
    team_memory: Option<crate::team::memory::Summary>,
    memory_source: Option<(session::JsonMemory, memory::RunPolicy)>,
    memory_prompt: Option<std::sync::Arc<Message>>,
    lifecycle: Option<Box<lifecycle_hooks::work::Run>>,
    pending_objective: bool,
    strict_input: model_modality::StrictInput,
    tool_catalog: ToolCatalog,
    tool_surface: ToolSurface,
    refresh: model_catalog::Refresh,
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
    tallies: report::Tallies,
    /// The calls that a team saves before they run.
    dispatched_tools: u64,
    told: lifecycle_hooks::handled::Told,
    ledger: report::Ledger,
    model_stage: ModelStage,
    /// The stage of each request that is part of the work.
    work_stage: ModelStage,
    budget: step_budget::State,
    loop_guard: loop_guard::Guard,
    work_clock: Option<work_clock::Clock>,
    request_limit: Option<model_request_limit::Limit>,
    request_images: request_images::Requests,
    validate_output: bool,
    maintenance: Option<maintenance_rounds::Maintenance>,
    maintenance_receipt: Option<maintenance_rounds::Receipt>,
    approval_pending: bool,
    session_operations: bool,
    retries: request_retry::RetryCounts,
    usage: usage::Usage,
    usage_required: bool,
    token_stop: Option<token_budget::Stop>,
    shortage: token_budget::Shortage,
    pending_token_reminder: Option<String>,
    history_needs_pairing: bool,
    text: text::Text,
    tool_conclusion: Option<String>,
    /// A nested call that still ran when its program ended the run.
    left_child: Option<String>,
    opened: report::Opened,
    pending: Vec<Pending>,
    recent_tool_results: Vec<String>,
    injected: injected::Queue,
}

impl AgentRun {
    fn initial_stage(config: &Config, catalog: &ToolCatalog) -> Result<ModelStage, Fault> {
        if !config.valid() {
            return Err(Fault::InvalidConfig);
        }
        Ok(ModelStage::new(config.structured_output, !catalog.is_empty()))
    }

    fn with_catalog(mut config: Config, tool_catalog: ToolCatalog) -> Result<Self, Fault> {
        let model_stage = Self::initial_stage(&config, &tool_catalog)?;
        Ok(Self {
            deep: deep::Run::for_mode(config.mode),
            confirmation: None,
            budget: step_budget::State::new(config.max_tool_calls),
            history: std::mem::take(&mut config.history).into(),
            config,
            team_controls: crate::team::managed_catalog::Offer::default(),
            context: None,
            team_memory: None,
            memory_source: None,
            memory_prompt: None,
            lifecycle: None,
            pending_objective: false,
            strict_input: model_modality::StrictInput::default(),
            tool_catalog,
            tool_surface: ToolSurface::Direct,
            refresh: model_catalog::Refresh::default(),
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
            tallies: report::Tallies::default(),
            dispatched_tools: 0,
            told: lifecycle_hooks::handled::Told::default(),
            ledger: report::Ledger::default(),
            model_stage,
            work_stage: model_stage,
            loop_guard: loop_guard::Guard::new(loop_guard::Limits::default()),
            work_clock: None,
            request_limit: None,
            request_images: request_images::Requests::default(),
            validate_output: false,
            maintenance: None,
            maintenance_receipt: None,
            approval_pending: false,
            session_operations: false,
            retries: request_retry::RetryCounts::default(),
            usage: usage::Usage::default(),
            usage_required: false,
            token_stop: None,
            shortage: token_budget::Shortage::default(),
            pending_token_reminder: None,
            history_needs_pairing: false,
            text: text::Text::default(),
            tool_conclusion: None,
            left_child: None,
            opened: report::Opened::default(),
            pending: Vec::new(),
            recent_tool_results: Vec::new(),
            injected: injected::Queue::default(),
        })
    }
}
