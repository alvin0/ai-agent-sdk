//! Session admission, transcript ownership, and publication.
mod admission;
mod commands;
mod compaction;
mod config;
pub(super) mod decode;
mod entry;
mod history;
mod history_view;
mod hook_timing;
mod host_access;
pub(crate) use host_access::leases::{idle, release_plan};
mod host_member_outcome;
mod injection;
mod input;
mod lifecycle;
mod lifecycle_transcript;
mod managed_members;
mod managed_queue;
mod managed_request;
mod memory_port;
mod memory_storage;
pub use memory_storage::JsonMemory;
mod observe;
mod program_port;
mod publication;
mod recovery_facts;
mod recovery_gate;
pub use recovery_gate::Context as TerminalRecoveryContext;
mod response;
mod runtime_memory;
mod runtime_memory_port;
pub use runtime_memory::{Load as RuntimeMemoryLoad, Request as RuntimeMemoryRequest, Save as RuntimeMemorySave};
mod shared_history;
mod source_catalog;
pub use shared_history::JsonHistory;
pub(super) use source_catalog::{Reference as SourceReference, Snapshot as SourceSnapshot};
mod team_sessions;
mod token_admission;
mod transitions;
mod turn_receipt;
mod usage_policy;
mod worker_config;
pub use team_sessions::{JsonTeamSessions, ManagedFault, MemberSession, SharedTeam};

use super::{
    AgentRun, Config, Fault, RunEvents, ToolCatalog,
    history_log::{HistoryLog, LimitsInput as HistoryLimits, Restored as RestoredHistory},
    memory::Config as MemoryConfig,
    protocol::{HookConfig, ToolRegistration},
    report::ModelRecord,
    session_stream::{Details as TraceDetails, StreamDelivery},
    wire::{WireFault, decode, encode},
};
use crate::model::Message;
use commands::{AbortStep, ModelTiming, Resume, Route, Start};
use config::SessionConfig;
use input::Input;
pub(super) use response::{PublicOutcome, TurnOutcome};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Stamp {
    pub(super) at: String,
    pub(super) monotonic_ms: f64,
    #[serde(skip_serializing)]
    pub(super) work: Option<super::work_clock::Sample>,
}

struct Active {
    run: AgentRun,
    run_id: String,
    report_trace_id: String,
    started: Stamp,
    model_calls: Vec<ModelRecord>,
    tool_source_snapshots: Vec<SourceReference>,
    publish_source_snapshots: bool,
    pending_tool_sources: Option<Box<source_catalog::Pending>>,
    pending_recovery: Option<Box<recovery_gate::Waiting>>,
    recovered: bool,
    caller_abort: Option<String>,
    sealed: bool,
    host_error: Option<super::FailureDiagnostic>,
    latest_assistant: Option<Arc<Message>>,
    committed_messages: usize,
    compaction_accounting: compaction::Accounting,
    model_host: Option<commands::ModelHost>,
    encoded_history: bool,
    maintenance_overflow: bool,
    stream: Option<StreamDelivery>,
    team_reporting: Option<response::TeamReporting>,
    observation: Option<Box<observe::Run>>,
    pending_usage: Option<Box<usage_policy::Pending>>,
    usage_errors: Vec<serde_json::Value>,
    token_budget: Option<super::token_budget::TokenBudget>,
    runtime_memory: runtime_memory_port::Run,
}

pub struct JsonSession {
    config: SessionConfig,
    request_images: Option<super::request_images::Retention>,
    tool_catalog: ToolCatalog,
    lifecycle: Option<Box<lifecycle::Host>>,
    lifecycle_pending: Option<Box<lifecycle::Pending>>,
    context_catalog: super::context_wave::Catalog,
    memory: Option<memory_storage::Storage>,
    memory_policy: Option<super::memory::RunPolicy>,
    memory_binding: Option<runtime_memory::Binding>,
    history: super::Messages,
    history_needs_pairing: bool,
    log: Box<HistoryLog>,
    shared_history: Option<shared_history::Checkpoint>,
    waiting: super::injected::Queue,
    active: Option<Active>,
    compaction_stage: compaction::Stage,
    compact_hook: Option<Box<compaction::PendingHook>>,
    compaction: Option<compaction::ActiveCompaction>,
    maintenance: Option<super::maintenance_rounds::Maintenance>,
    next_effect: u32,
    detached_around: super::around_detached::Transfers,
    team_memory: Option<crate::team::memory::Summary>,
    observe_team: bool,
    terminal_only: Option<bool>,
}

impl JsonSession {
    pub fn new(config: &str) -> Result<Self, WireFault> {
        Self::from_config(decode(config)?)
    }

    fn initialize_log(
        config: &mut SessionConfig,
    ) -> Result<(HistoryLog, Vec<std::sync::Arc<crate::model::Message>>), WireFault> {
        let mut log = HistoryLog::new(std::mem::take(&mut config.history_limits)).map_err(WireFault::Run)?;
        if config.drop_pruned_images {
            log.persist_images(config.keep_latest_images.ok_or(WireFault::Run(Fault::InvalidConfig))?)?;
        }
        let restored = config.restored_history.take();
        let history = restored.map(|rows| log.restore(rows)).transpose()?.unwrap_or_default();
        Ok((log, history))
    }

    fn from_config(mut config: SessionConfig) -> Result<Self, WireFault> {
        let memory_policy = config.memory.as_ref().map(MemoryConfig::run_policy);
        let mut memory = memory_storage::initialize(&mut config)?;
        let lifecycle = lifecycle::Host::capture(std::mem::take(&mut config.lifecycle), config.lifecycle_resumed)?;
        let (log, history) = Self::initialize_log(&mut config)?;
        if let Some((memory, first)) = memory
            .as_mut()
            .zip(history.iter().find(|item| super::history_log::human_input(item)))
        {
            let at = config
                .initialized_at
                .as_deref()
                .ok_or(WireFault::Run(Fault::InvalidMemory))?;
            memory.capture_objective(first, at).map_err(WireFault::Run)?;
        }
        if !config.guard_limits.valid()
            || config
                .final_report_reserve_tokens
                .is_some_and(|reserve| !reserve.valid_for(config.max_total_tokens))
        {
            return Err(WireFault::Run(Fault::InvalidConfig));
        }
        if config.usage_policy.as_ref().is_some_and(|policy| !policy.validate()) {
            return Err(WireFault::Run(Fault::InvalidConfig));
        }
        let tool_catalog = AgentRun::catalog(
            std::mem::take(&mut config.tools),
            (config.mode, config.user_input.is_some()),
        )
        .map_err(WireFault::Run)?;
        let context_catalog =
            super::context_wave::Catalog::new(std::mem::take(&mut config.context_sections)).map_err(WireFault::Run)?;
        let maintenance = config
            .automatic_compaction
            .map(super::maintenance_rounds::Maintenance::new);
        Ok(Self {
            request_images: super::request_images::Retention::capture(config.keep_latest_images)?,
            config,
            maintenance,
            tool_catalog,
            lifecycle,
            lifecycle_pending: None,
            context_catalog,
            memory: memory.map(|memory| memory_storage::Storage::Owned(Box::new(memory))),
            memory_policy,
            history_needs_pairing: super::history_pairing::has_call(&history),
            history: history.into(),
            log: Box::new(log),
            shared_history: None,
            memory_binding: None,
            waiting: super::injected::Queue::default(),
            active: None,
            compaction_stage: compaction::Stage::default(),
            compact_hook: None,
            compaction: None,
            next_effect: 0,
            detached_around: super::around_detached::Transfers::default(),
            team_memory: None,
            observe_team: false,
            terminal_only: None,
        })
    }

    pub fn start(&mut self, input: &str) -> Result<String, WireFault> {
        self.start_run(decode(input)?, None, |value| value.encode())
    }

    pub fn start_attached(&mut self, input: &str, max_events: f64, max_bytes: f64) -> Result<String, WireFault> {
        let queue = RunEvents::attached(max_events, max_bytes).map_err(WireFault::Run)?;
        self.start_run(decode(input)?, Some(queue), |value| value.encode())
    }

    pub fn start_stream(&mut self, input: &str, queue: &RunEvents) -> Result<String, WireFault> {
        self.start_run(decode(input)?, Some(queue.clone()), |value| value.encode())
    }

    fn start_run<T>(
        &mut self,
        input: Start,
        queue: Option<RunEvents>,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        if self.lifecycle.is_some() {
            return self.begin_lifecycle(input, queue, emit);
        }
        self.start_admitted(input, queue, emit)
    }

    fn start_admitted<T>(
        &mut self,
        input: Start,
        queue: Option<RunEvents>,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let (step, stamp) = self.start_run_step(input, queue)?;
        self.observed_publish(step, (stamp, true, super::event_queue::Delivery::default()), emit)
    }

    fn start_run_step(
        &mut self,
        mut input: Start,
        queue: Option<RunEvents>,
    ) -> Result<(super::Step, Stamp), WireFault> {
        use super::{session_stream::Surface, token_budget::MissingUsage};
        let missing_usage = if input.trace_details.surface == Surface::Agent {
            MissingUsage::Stop
        } else {
            MissingUsage::CountKnown
        };
        let (stream, message) = self.admit_start(&mut input, queue)?;
        let memory_binding = self.prepare_memory_binding(input.memory_binding.take())?;
        self.commit_waiting()?;
        let turn = self.log.turn_with(message.as_deref());
        let report_trace_id = input.report_trace_id.take().unwrap_or_else(|| input.trace_id.clone());
        let observation = observe::open_for_start(&mut input, &report_trace_id);
        let observed = stream.is_some() || observation.is_some();
        let mut run = self.prepare_started_run(&mut input, turn, observed)?;
        let mut runtime_memory = runtime_memory_port::Run::default();
        let (step, pending_tool_sources) = self.start_owned_effects(
            (&mut run, &mut runtime_memory),
            (message, memory_binding.as_ref()),
            &mut input,
        )?;
        if let Some(binding) = memory_binding {
            self.memory_binding = Some(binding);
        }
        run.history
            .begin_projection(input.retain_messages && !input.encoded_history);
        let committed_messages = run.history.len();
        self.active = Some(Active {
            run,
            run_id: input.run_id,
            report_trace_id,
            started: input.stamp.clone(),
            model_calls: Vec::new(),
            pending_tool_sources,
            pending_recovery: None,
            recovered: false,
            tool_source_snapshots: Vec::new(),
            publish_source_snapshots: false,
            caller_abort: None,
            sealed: false,
            host_error: None,
            latest_assistant: None,
            committed_messages,
            compaction_accounting: compaction::Accounting::default(),
            model_host: input.model_host,
            encoded_history: input.encoded_history,
            maintenance_overflow: false,
            stream,
            team_reporting: self.observe_team.then(response::TeamReporting::default),
            observation,
            pending_usage: None,
            runtime_memory,
            usage_errors: Vec::new(),
            token_budget: self.config.max_total_tokens.map(|maximum| {
                super::token_budget::TokenBudget::new(maximum, missing_usage)
                    .with_reserve(self.config.final_report_reserve_tokens)
            }),
        });
        Ok((step, input.stamp))
    }

    fn prepare_run(
        &self,
        run: &mut AgentRun,
        (structured_output, native_tools, tools_disabled, validate_output): (bool, bool, bool, bool),
        (stamp, run_id): (&Stamp, &str),
    ) -> Result<(), WireFault> {
        if structured_output && (native_tools || tools_disabled) {
            run.model_stage = super::ModelStage::new(true, !tools_disabled);
        }
        run.tool_surface = if tools_disabled {
            super::ToolSurface::Disabled
        } else {
            super::ToolSurface::Catalog { native: native_tools }
        };
        run.validate_output = validate_output;
        run.session_operations = self.memory.is_some();
        run.history_needs_pairing = self.history_needs_pairing;
        run.next_id = self.next_effect;
        run.loop_guard = super::loop_guard::Guard::new(self.config.guard_limits);
        run.work_clock = self
            .config
            .max_turn_duration_ms
            .map(|limit| {
                let at = stamp.work.as_ref().ok_or(Fault::CompletionKind)?.at;
                super::work_clock::Clock::new(at, limit)
            })
            .transpose()
            .map_err(WireFault::Run)?;
        run.message_seed = Some(run_id.to_owned());
        Ok(())
    }

    fn new_run(
        &self,
        trace_id: String,
        (turn, emit_events, structured_output): (u32, bool, bool),
        route: Option<Route>,
    ) -> Result<AgentRun, WireFault> {
        let Route { provider, model } = route.unwrap_or_else(|| Route {
            provider: self.config.provider.clone(),
            model: self.config.model.clone(),
        });
        AgentRun::with_catalog(
            Config {
                mode: self.config.mode,
                structured_output,
                provider,
                model,
                trace_id,
                turn,
                max_parallel: self.config.max_parallel,
                max_turns: self.config.max_turns,
                finalize_steps: self.config.finalize_steps,
                user_input: self.config.user_input,
                max_tool_calls: self.config.max_tool_calls,
                max_tool_result_bytes: self.config.max_tool_result_bytes,
                max_tool_duration: self.config.max_tool_duration,
                max_tool_result_tokens: self.config.max_tool_result_tokens,
                spill_tool_output: self.config.spill_tool_output,
                tool_budget_policy: self.config.tool_budget_policy,
                tools: Vec::new(),
                legacy_tool_errors: self.config.legacy_tool_errors,
                custom_tool_errors: self.config.custom_tool_errors,
                use_tool_scheduler: self.config.use_tool_scheduler,
                emit_events,
                hooks: self.config.hooks,
                model_limits: self.config.model_limits,
                approval_broker: self.config.approval_broker,
                tool_policy: self.config.tool_policy.clone(),
                history: Vec::new(),
            },
            Arc::clone(&self.tool_catalog),
        )
        .map(|mut run| {
            if let Some(reminders) = &self.config.tool_budget_remind_at {
                run.budget.set_reminders(self.config.max_tool_calls, reminders);
            }
            run
        })
        .map_err(WireFault::Run)
    }

    pub fn take_detached_around(&mut self, id: f64) -> Result<super::Detached, WireFault> {
        self.detached_around.claim(id)
    }

    pub fn snapshot(&self) -> Result<String, WireFault> {
        encode(&self.log.snapshot())
    }
}
