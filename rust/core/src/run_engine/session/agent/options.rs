//! Session options are resolved before opening resources. Missing options inherit.
pub(crate) mod creation;
pub(crate) mod drive;
mod runtime;
use super::{Error, Limits};
use serde::Deserialize;

impl super::Definition {
    /// Set an explicit instruction string. An omitted prompt remains permitted for low-level turns.
    pub fn set_instructions(&mut self, text: String) -> Result<(), Error> {
        if !crate::agent_mode::definition::valid_units(text.encode_utf16(), false) {
            return Err(Error::config(crate::agent_definition::definition::invalid_label(
                "instructions",
            )));
        }
        self.instructions = text;
        Ok(())
    }

    pub(super) fn validate_model_options(&self) -> Result<(), Error> {
        use crate::agent_definition::definition;
        if self.limits.steps == Some(0) {
            return Err(Error::config(definition::MAX_TURNS_ERROR));
        }
        if self.limits.tool_calls == Some(0) {
            return Err(Error::config(definition::MAX_CALLS_ERROR));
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
            return Err(Error::config(definition::CONTEXT_ERROR));
        }
        if let Some(items) = &self.input_modalities
            && crate::agent_mode::definition::invalid_modalities(items.is_empty(), || {
                let mut seen = std::collections::HashSet::new();
                Ok::<_, Error>(items.iter().any(|item| !seen.insert(*item)))
            })?
        {
            return Err(Error::config(crate::agent_definition::definition::MODALITIES_ERROR));
        }
        Ok(())
    }

    /// Resolve the session's limits and memory setting before opening any host resource.
    pub fn resolve(&self, limits: Limits, memory: Option<bool>) -> Result<Self, Error> {
        let mut options = self.session_options();
        options.limits = limits;
        options.memory = memory;
        self.resolve_options(options)
    }

    /// Validate the chosen resources and merge overrides before opening the provider.
    pub fn resolve_options(&self, options: super::SessionOptions) -> Result<Self, Error> {
        options
            .validate_broker()
            .map_err(|fault| Error::config(fault.message))?;
        options.limits.check()?;
        let mut resolved = Self {
            image_retention: options.image_retention.clone(),
            history_limits: options.history_limits.clone(),
            memory: options.configuration().memory.enabled(self.memory),
            limits: options.limits.resolve(self.limits),
            ledger_limits: options.ledger_limits.or(self.ledger_limits),
            ..self.clone()
        };
        resolved.resolve_programs(options.program_scope)?;
        Ok(resolved)
    }

    /// Begin a session with the resources declared by this definition.
    pub fn session_options(&self) -> super::SessionOptions {
        let (skills, allowed) = self.skills.as_deref().map(|source| source.counts()).unwrap_or_default();
        super::SessionOptions {
            skills,
            allowed,
            id: self.id.clone(),
            mode: self.mode.name().to_owned(),
            tools: !self.tools.is_empty() || !self.native_tools.is_empty(),
            ..Default::default()
        }
    }
}

/// Inputs needed to select a session's resources, independent of their host representation.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionOptions {
    /// Session code mode restrictions. Inherit the agent configuration when absent.
    #[serde(skip)]
    pub program_scope: Option<crate::code_mode::ProgramScope>,
    /// Work and time limits supplied by the host.
    #[serde(skip)]
    pub limits: Limits,
    /// Optional caps on ledger records. Defaults to no limits.
    #[serde(skip)]
    pub ledger_limits: Option<super::LedgerLimits>,
    /// Storage limits for this conversation. Missing fields inherit the standard journal limits.
    #[serde(skip)]
    pub history_limits: crate::history::storage::HistoryLimits,
    /// Image retention selected for this session. By default all images are retained.
    #[serde(skip)]
    pub image_retention: Option<crate::run_engine::retention::ImageRetention>,
    /// Whether to enable task memory, inheriting the definition when absent.
    pub memory: Option<bool>,
    pub(super) snapshot: bool,
    pub(super) mode: String,
    pub(super) id: String,
    pub(super) broker: bool,
    pub(super) history: bool,
    pub(super) images: bool,
    pub(super) sections: bool,
    pub(super) extra_sections: bool,
    pub(super) skills: u32,
    pub(super) extra_skills: u32,
    pub(super) allowed: Option<u32>,
    pub(super) tools: bool,
    pub(super) extra_tools: bool,
    pub(super) team: bool,
    pub(super) team_enabled: bool,
    pub(super) access: Option<String>,
    pub(super) code_mode: Option<bool>,
    pub(super) default_code_mode: bool,
    pub(super) programs: bool,
    pub(super) named_choice: bool,
    pub(super) compaction: Compaction,
    pub(super) runtime: runtime::Runtime,
}

impl SessionOptions {
    pub(crate) fn check_names(mut self, additional: bool) -> bool {
        self.extra_tools = additional;
        self.configuration().identity
    }

    /// Apply direct-entry defaults before opening the journal. Task memory is opt-in on a direct invocation.
    pub fn for_direct(&mut self, definition: &super::Definition) {
        self.memory = self.memory.or(definition.memory).or(Some(false));
    }

    pub(super) fn selected_memory(&self) -> MemorySelection {
        MemorySelection::select(self.memory)
    }
}

/// Session policy overrides the definition, including an explicit opt-out.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct Compaction {
    pub(in crate::run_engine) default_enabled: bool,
    pub(in crate::run_engine) enabled: Option<bool>,
}

pub(in crate::run_engine) use crate::agent_definition::inherit::CompactionSource;

impl Compaction {
    /// Select a compactor without inspecting any host resource.
    pub(in crate::run_engine) fn source(self) -> CompactionSource {
        crate::agent_definition::inherit::compaction_source(self.enabled, self.default_enabled)
    }
}

/// Choice of task memory for the new session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum MemorySelection {
    Disabled,
    Definition,
    Session,
}

impl MemorySelection {
    pub(crate) const fn select(setting: Option<bool>) -> Self {
        match setting {
            Some(false) => Self::Disabled,
            Some(true) => Self::Session,
            None => Self::Definition,
        }
    }

    pub(super) fn enabled(self, default: Option<bool>) -> Option<bool> {
        match self {
            Self::Disabled => Some(false),
            Self::Session => Some(true),
            Self::Definition => default,
        }
    }
}

/// Work limits override the definition. All other limits are applied to the new session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum WorkLimit {
    Steps,
    ToolCalls,
}

impl WorkLimit {
    pub(crate) const ORDER: [Self; 2] = [Self::Steps, Self::ToolCalls];

    fn field(self, limits: &mut Limits) -> &mut Option<u32> {
        match self {
            Self::Steps => &mut limits.steps,
            Self::ToolCalls => &mut limits.tool_calls,
        }
    }
}

impl Limits {
    pub(super) fn resolve(mut self, mut defaults: Self) -> Self {
        for limit in WorkLimit::ORDER {
            if let Some(value) = limit.field(&mut self).take() {
                *limit.field(&mut defaults) = Some(value);
            }
        }
        Self {
            parallel: self.parallel.or(defaults.parallel),
            total_tokens: self.total_tokens.or(defaults.total_tokens),
            model_timeout: self.model_timeout.or(defaults.model_timeout),
            model_idle: self.model_idle.or(defaults.model_idle),
            teardown_timeout: self.teardown_timeout.or(defaults.teardown_timeout),
            timeout: self.timeout.or(defaults.timeout),
            final_report_reserve_tokens: self
                .final_report_reserve_tokens
                .or(defaults.final_report_reserve_tokens),
            finalize_steps: self.finalize_steps.or(defaults.finalize_steps),
            turn_duration: self.turn_duration.or(defaults.turn_duration),
            model_request_bytes: self.model_request_bytes.or(defaults.model_request_bytes),
            model_response_bytes: self.model_response_bytes.or(defaults.model_response_bytes),
            model_stream_events: self.model_stream_events.or(defaults.model_stream_events),
            tool_result_bytes: self.tool_result_bytes.or(defaults.tool_result_bytes),
            tool_duration: self.tool_duration.or(defaults.tool_duration),
            tool_result_tokens: self.tool_result_tokens.or(defaults.tool_result_tokens),
            tool_result_overflow: self.tool_result_overflow.or(defaults.tool_result_overflow),
            guards: self.guards.or(defaults.guards),
            on_exhausted: self.on_exhausted.or(defaults.on_exhausted),
            ..defaults
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_only_override_present_values() {
        let defaults = Limits {
            steps: Some(3),
            tool_calls: Some(4),
            parallel: Some(5),
            ..Limits::default()
        };
        let chosen = Limits {
            steps: Some(1),
            ..Limits::default()
        }
        .resolve(defaults);
        assert_eq!(
            (chosen.steps, chosen.tool_calls, chosen.parallel),
            (Some(1), Some(4), Some(5))
        );
        assert_eq!(MemorySelection::select(None).enabled(Some(false)), Some(false));
        assert_eq!(MemorySelection::select(Some(false)).enabled(Some(true)), Some(false));
    }
}
