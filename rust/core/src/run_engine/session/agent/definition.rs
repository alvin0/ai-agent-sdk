//! Validated inputs shared by resident sessions and host builders.
use super::{Error, JsonSession, SessionConfig, ToolRegistration};
use crate::tool::definition::admit_tool;
use serde::Serialize;
use serde_json::Value;
use std::{collections::HashSet, sync::Arc, time::Duration};

pub(in crate::run_engine) const DEFAULT_PARALLEL: u64 = 8;

/// A tool advertised to the model. Execution capabilities remain in the host.
#[derive(Clone, Debug, Serialize)]
pub struct ToolSchema {
    /// Name in a model tool call.
    pub name: String,
    /// Human-readable purpose.
    pub description: String,
    /// JSON schema for the model's arguments.
    pub parameters: Value,
    /// Maximum body execution time.
    #[serde(skip)]
    pub timeout: Option<Duration>,
}

impl ToolSchema {
    fn check(&self, budget: super::ToolBudget) -> Result<(), Error> {
        let duration = self.timeout.map(|d| d.as_secs_f64() * 1000.0);
        let tokens = budget.max_output_tokens.map(f64::from);
        if admit_tool(&self.name, &self.description, duration, tokens) < 0.0 || !self.parameters.is_object() {
            return Err(Error::config(format!("invalid tool definition: {}", self.name)));
        }
        Ok(())
    }

    pub(super) fn register(&self, budget: super::ToolBudget) -> ToolRegistration {
        ToolRegistration::callback(
            self.name.clone(),
            self.timeout.map(|d| d.as_secs_f64() * 1000.0),
            budget,
        )
    }
}

/// Optional limits. An absent limit inherits its enclosing definition.
#[derive(Clone, Copy, Debug, Default)]
pub struct Limits {
    /// Work steps before the final answer.
    pub steps: Option<u32>,
    /// Independent tools allowed to overlap.
    pub parallel: Option<u32>,
    /// Number of charged calls.
    pub tool_calls: Option<u32>,
    /// Input and output tokens combined.
    pub total_tokens: Option<u32>,
    /// Maximum elapsed time of a model call.
    pub model_timeout: Option<Duration>,
    /// Time to await an interrupted model stream's cleanup. Defaults to 30 seconds.
    pub teardown_timeout: Option<Duration>,
    /// Maximum interval between chunks.
    pub model_idle: Option<Duration>,
    /// Maximum elapsed time of a run.
    pub timeout: Option<Duration>,
    /// Hold these tokens back for the final answer. Defaults to zero.
    pub final_report_reserve_tokens: Option<u32>,
    /// Additional finalization steps in deep mode, from zero (default) to eight.
    pub finalize_steps: Option<u8>,
    /// Elapsed work time before requesting the final answer. Unbounded by default.
    pub turn_duration: Option<Duration>,
    /// Maximum serialized request bytes, including the system, tools and projected history.
    /// By default the session inherits its agent's request limit.
    pub model_request_bytes: Option<u32>,
    /// Bytes accepted from a model response. Defaults to 32 MiB.
    pub model_response_bytes: Option<u32>,
    /// Stream events per response. Defaults to the engine limit.
    pub model_stream_events: Option<u32>,
    /// Maximum bytes in a tool result. Defaults to the engine limit.
    pub tool_result_bytes: Option<u32>,
    /// Time for the tool pipeline. No additional deadline by default.
    pub tool_duration: Option<Duration>,
    /// Overflow policy. Defaults to storing large results when a store is configured.
    pub tool_result_overflow: Option<crate::tool::errors::ToolOutputOverflowPolicy>,
    /// Maximum tokens in a tool result. Defaults to 10,000.
    pub tool_result_tokens: Option<u32>,
    /// Repetition and error thresholds. Defaults to warnings only.
    pub guards: Option<super::GuardLimits>,
    /// How to finish after using the tool budget. Defaults to forcing a final answer.
    pub on_exhausted: Option<super::ToolBudgetPolicy>,
}

impl Limits {
    fn apply(self, config: &mut SessionConfig) -> Result<(), Error> {
        config.max_parallel = self.parallel.map_or(DEFAULT_PARALLEL, u64::from);
        config.max_turns = self.steps.map(u64::from);
        config.max_tool_calls = self.tool_calls.map(f64::from);
        config.max_total_tokens = self
            .total_tokens
            .map(f64::from)
            .map(TryInto::try_into)
            .transpose()
            .map_err(|_| Error::config("invalid token budget"))?;
        config.final_report_reserve_tokens = self
            .final_report_reserve_tokens
            .map(f64::from)
            .map(TryInto::try_into)
            .transpose()
            .map_err(|_| Error::config("invalid report reserve"))?;
        config.max_turn_duration_ms = self
            .turn_duration
            .map(|duration| {
                let ms = u64::try_from(duration.as_nanos().div_ceil(1_000_000))
                    .map_err(|_| Error::config("turn duration outside the supported range"))?;
                crate::run_engine::work_clock::Limit::try_from(ms).map_err(Error::config)
            })
            .transpose()?;
        config.guard_limits = self.guards.unwrap_or_default();
        config.finalize_steps = self.finalize_steps.unwrap_or_default();
        config.max_tool_duration = self
            .tool_duration
            .map(|duration| {
                crate::run_engine::tool_deadline::PipelineDeadline::timed(duration)
                    .ok_or_else(|| Error::config("invalid tool duration"))
            })
            .transpose()?;
        config.max_tool_result_bytes = Some(
            self.tool_result_bytes
                .map_or(crate::tool::result::RESULT_BYTES, u64::from),
        );
        config.max_tool_result_tokens = self.tool_result_tokens.map(Into::into);
        config.tool_budget_policy = self.on_exhausted.unwrap_or_default();
        Ok(())
    }

    pub(super) fn check(self) -> Result<(), Error> {
        let counts = [
            self.steps,
            self.parallel,
            self.tool_calls,
            self.total_tokens,
            self.tool_result_bytes,
            self.tool_result_tokens,
            self.model_request_bytes,
            self.model_response_bytes,
            self.model_stream_events,
        ];
        let times = [
            self.model_timeout,
            self.model_idle,
            self.teardown_timeout,
            self.timeout,
            self.turn_duration,
            self.tool_duration,
        ];
        if counts.contains(&Some(0)) || times.into_iter().flatten().any(|d| d.is_zero()) {
            return Err(Error::config("limits must be positive"));
        }
        if self
            .teardown_timeout
            .is_some_and(|duration| duration > Duration::from_millis(u64::from(u32::MAX)))
        {
            return Err(Error::config("model teardown outside the supported range"));
        }
        self.model_limits().map(drop)
    }

    fn model_limits(self) -> Result<crate::run_engine::turn::ModelLimits, Error> {
        let mut result = crate::run_engine::turn::ModelLimits::timed(self.model_timeout, self.model_idle)
            .ok_or_else(|| Error::config("model deadline outside the supported range"))?;
        result.max_model_response_bytes = self.model_response_bytes.map(u64::from);
        result.max_model_stream_events = self.model_stream_events.map(u64::from);
        Ok(result)
    }
}

/// Immutable agent settings. A session receives its own copy before applying overrides.
#[derive(Clone, Debug, Default)]
pub struct Definition {
    /// Optional callbacks for reviewing a final answer. No custom review by default.
    pub finalize: Option<super::TurnFinalize>,
    /// Remaining calls that trigger a reminder. Omission selects the built-in schedule.
    pub tool_budget_remind_at: Option<Vec<u32>>,
    /// Source ids and revisions in registration order. Empty for agents using only fixed tools.
    pub source_revisions: Vec<(String, String)>,
    /// Output schemas by tool name. Omitted entries are unchecked.
    pub tool_outputs: std::collections::BTreeMap<String, Arc<Value>>,
    /// Sources for application tools, keyed by name. Tools are ungrouped by default.
    pub tool_sources: std::collections::BTreeMap<String, String>,
    /// Program capabilities for this agent. No program is installed by default.
    pub programs: Vec<crate::code_mode::ProgramPolicy>,
    /// How the agent completes a turn. Basic by default.
    pub mode: super::controls::AgentMode,
    /// Progress commentary policy. Automatic by default.
    pub commentary: super::controls::Commentary,
    /// Application's stable name for this agent.
    pub id: String,
    /// Display name. Defaults to the agent's initial identifier.
    pub name: Option<String>,
    /// Description for other participants. Omitted by default.
    pub description: Option<String>,
    /// Provider identity used for model resolution.
    pub provider: String,
    /// Requested model ID.
    pub model: String,
    /// Provider-defined reasoning effort. Absent by default.
    pub effort: Option<String>,
    /// Output ceiling for each model step. None leaves it to the provider.
    pub max_tokens: Option<u32>,
    /// Instructions supplied by the application.
    pub instructions: String,
    /// Optional skill configuration. Absent by default.
    pub skills: Option<Box<crate::skill::provider::AgentSkills>>,
    /// Ordered tool catalog.
    pub tools: Arc<[ToolSchema]>,
    /// Tools run by the provider, empty by default.
    pub native_tools: Arc<[super::NativeTool]>,
    /// Provider headers and body fields, absent by default.
    pub provider_options: Option<Arc<super::ProviderOptions>>,
    /// Selection requested of the model. Absent by default.
    pub tool_choice: Option<super::ToolChoice>,
    /// Expected final answer format. Unconstrained by default.
    pub output_format: Option<super::OutputFormat>,
    /// Non-default limits, keyed by tool name. Empty by default.
    pub tool_budgets: std::collections::BTreeMap<String, super::ToolBudget>,
    /// A store is mounted with its read tool. False by default.
    pub spill_tool_output: bool,
    /// Session journal capacity. Defaults to 100,000 entries, 16 MiB each and 128 MiB total.
    pub history_limits: crate::history::storage::HistoryLimits,
    /// Session image policy. None keeps all images.
    pub image_retention: Option<crate::run_engine::retention::ImageRetention>,
    /// Optional window of the main model. Unset by default.
    pub context_window: Option<u32>,
    /// Summary policy. None disables both manual and automatic compaction.
    pub compaction: Option<super::Compaction>,
    /// Definition defaults.
    pub limits: Limits,
    /// Per-run ledger caps. None by default.
    pub ledger_limits: Option<super::LedgerLimits>,
    /// Missing model usage policy. Warn by default.
    pub usage_policy: super::UsageSettings,
    /// Whether to include task memory. Defaults to enabled.
    pub memory: Option<bool>,
    /// Optional initial notes and storage settings. Inherits the memory defaults if absent.
    pub memory_config: Option<super::AgentMemoryConfig>,
    /// The host provides a decision after an eligible failed model request.
    pub on_request_error: bool,
    /// Hook, interceptor and approval capabilities supplied by the host.
    pub callbacks: super::Callbacks,
    /// Ordered foreground handlers. Empty by default.
    pub lifecycle: Vec<super::Hook>,
    /// Registered resolver descriptions in callback order. Empty by default.
    pub context_sections: Vec<super::context::ContextRegistration>,
}

impl Definition {
    /// Start an agent with automatic context maintenance enabled.
    pub fn new(id: String) -> Self {
        Self {
            name: Some(id.clone()),
            id,
            compaction: Some(super::Compaction::default()),
            ..Self::default()
        }
    }

    /// Validate before registering any model or opening a session.
    pub fn validate(&self) -> Result<(), Error> {
        if let Some(memory) = &self.memory_config {
            memory.validate()?;
        }
        for (field, value) in [
            ("agent", &self.id),
            ("provider", &self.provider),
            ("model", &self.model),
        ] {
            if value.is_empty() || value.trim() != value {
                return Err(Error::config(format!("invalid {field} identifier")));
            }
        }
        for (key, label) in [("name", &self.name), ("description", &self.description)] {
            if label
                .as_ref()
                .is_some_and(|text| !crate::agent_mode::definition::valid_units(text.encode_utf16(), false))
            {
                return Err(Error::config(crate::agent_definition::definition::invalid_label(key)));
            }
        }
        if let Some(effort) = &self.effort
            && !crate::agent_mode::definition::valid_units(effort.encode_utf16(), false)
        {
            return Err(Error::config("agent effort must be a non-empty string"));
        }
        if self
            .max_tokens
            .is_some_and(|n| !crate::tool::definition::positive_safe_integer(n.into()))
        {
            return Err(Error::config(crate::agent_definition::definition::MAX_TOKENS_ERROR));
        }
        if let Some(format) = &self.output_format {
            format.validate()?;
        }
        if self.context_window == Some(0) {
            return Err(Error::config("context window must be positive"));
        }
        if let Some(policy) = &self.compaction {
            policy.validate()?;
        }
        if let Some(policy) = &self.image_retention {
            policy.validate().map_err(Error::config)?;
        }
        self.history_limits
            .resolve()
            .map_err(|fault| Error::config(fault.message))?;
        self.check_skills()?;
        self.limits.check()?;
        self.check_selection(self.schema_names(&self.tools)?)
    }

    pub(super) fn schema_names<'a>(&self, tools: &'a [ToolSchema]) -> Result<HashSet<&'a str>, Error> {
        let mut names = HashSet::new();
        for schema in tools {
            schema.check(self.budget(schema))?;
            if !names.insert(schema.name.as_str()) {
                return Err(Error::config(format!("duplicate tool: {}", schema.name)));
            }
        }
        Ok(names)
    }
    pub(super) fn create(
        &self,
        at: String,
        snapshot: Option<super::SessionSnapshot>,
        history: Option<crate::run_engine::History>,
    ) -> Result<JsonSession, Error> {
        let mut config = self.configuration(at)?;
        if let Some(snapshot) = snapshot {
            snapshot.apply(&self.id, &mut config)?;
        }
        JsonSession::with_initial_history(config, history).map_err(|fault| Error::config(fault.to_string()))
    }
    pub(in crate::run_engine::session) fn configuration(&self, at: String) -> Result<SessionConfig, Error> {
        self.validate()?;
        let mut config = SessionConfig {
            provider: self.provider.clone(),
            model: self.model.clone(),
            model_limits: self.limits.model_limits()?,
            ledger_limits: self.ledger_limits.map(Into::into),
            usage_policy: self.usage_policy.0,
            tools: self.tools.iter().map(|tool| tool.register(self.budget(tool))).collect(),
            spill_tool_output: self.uses_spill_store(),
            history_limits: self.history_limits.clone(),
            images: self.image_retention.as_ref().map(|policy| policy.policy()),
            memory: self
                .memory
                .unwrap_or(true)
                .then(|| self.memory_config.clone().unwrap_or_default()),
            initialized_at: Some(at),
            context_sections: self.context_sections.clone(),
            hooks: crate::run_engine::protocol::HookConfig {
                on_request_error: self.on_request_error,
                ..Default::default()
            },
            use_tool_scheduler: true,
            legacy_tool_errors: self.callbacks.tool_rendering.disabled(),
            custom_tool_errors: self.callbacks.tool_rendering.customized(),
            ..SessionConfig::default()
        };
        self.limits.apply(&mut config)?;
        self.configure_review(&mut config)?;
        config.automatic_compaction =
            self.compaction
                .as_ref()
                .map(|policy| crate::run_engine::maintenance_rounds::Config {
                    auto: policy.auto
                        && crate::memory::CompactionBudgetInput::bounded(
                            self.context_window.is_some(),
                            policy.max_input_tokens.is_some(),
                        ),
                    pressure_retries: policy.compaction_retries,
                    overflow_retries: policy.max_overflow_retries,
                });
        self.enable_controls(&mut config)?;
        self.callbacks.configure(&mut config)?;
        config.lifecycle = super::Hook::registry(&self.lifecycle)?;
        Ok(config)
    }
}

impl Definition {
    /// Resolve any separate summary route when opening the session.
    pub fn summary_provider<T>(&self, resolve: impl FnOnce(&str) -> Option<T>) -> Result<Option<T>, Error> {
        self.compaction
            .as_ref()
            .and_then(|policy| policy.summarization_provider.as_deref())
            .map(|name| resolve(name).ok_or_else(|| Error::config(format!("no model provider registered for {name}"))))
            .transpose()
    }

    /// Verify that the selected provider can serve the configured route.
    pub fn require_provider<T>(&self, provider: Option<T>) -> Result<T, Error> {
        provider.ok_or_else(|| Error::config(format!("no model provider registered for {}", self.provider)))
    }
}
