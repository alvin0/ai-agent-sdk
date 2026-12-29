//! Typed session configuration decoded once before allocating the run handle.
use super::{HistoryLimits, HookConfig, MemoryConfig, RestoredHistory, ToolRegistration, hook_timing};
use crate::run_engine as engine;
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SessionConfig {
    #[serde(default)]
    pub(super) mode: engine::deep::Mode,
    pub(super) provider: String,
    pub(super) model: String,
    /// The definition names the input kinds of its model. Only the registry
    /// projects a request to them.
    #[serde(default)]
    pub(super) project_inputs: bool,
    pub(super) max_parallel: u64,
    pub(super) max_turns: Option<u64>,
    #[serde(default)]
    pub(super) guard_limits: engine::loop_guard::Limits,
    pub(super) max_turn_duration_ms: Option<engine::work_clock::Limit>,
    #[serde(default)]
    pub(super) finalize_steps: u8,
    #[serde(default)]
    pub(super) finalize_tools: Option<Vec<String>>,
    pub(super) user_input: Option<engine::deep::clarification::Policy>,
    pub(super) max_tool_calls: Option<f64>,
    pub(super) tool_budget_remind_at: Option<engine::step_budget::Reminders>,
    pub(super) final_report_reserve_tokens: Option<engine::token_budget::Reserve>,
    #[serde(default)]
    pub(super) external_accounting: bool,
    pub(super) max_total_tokens: Option<engine::token_budget::Limit>,
    pub(super) max_tool_result_bytes: Option<u64>,
    pub(super) max_tool_duration: Option<engine::tool_deadline::PipelineDeadline>,
    #[serde(default)]
    pub(super) spill_tool_output: bool,
    pub(super) max_tool_result_tokens: Option<engine::tool_result::TokenLimit>,
    #[serde(default)]
    pub(super) tool_budget_policy: engine::step_budget::ToolBudgetPolicy,
    pub(super) tools: Vec<ToolRegistration>,
    #[serde(default, deserialize_with = "skill_controls")]
    pub(super) managed_skill_tools: Vec<String>,
    #[serde(default)]
    pub(super) lifecycle: Vec<engine::lifecycle_hooks::dispatch::Hook>,
    #[serde(default)]
    pub(super) lifecycle_resumed: bool,
    #[serde(default)]
    pub(super) context_sections: Vec<engine::context_wave::Registration>,
    #[serde(default)]
    pub(super) legacy_tool_errors: bool,
    #[serde(default)]
    pub(super) custom_tool_errors: bool,
    #[serde(default)]
    pub(super) use_tool_scheduler: bool,
    #[serde(default)]
    pub(super) hooks: HookConfig,
    pub(super) hook_timing: Option<hook_timing::Limits>,
    #[serde(default)]
    pub(super) model_limits: engine::turn::ModelLimits,
    #[serde(default)]
    pub(super) approval_broker: bool,
    pub(super) usage_policy: Option<engine::usage_policy::Config>,
    pub(super) ledger_limits: Option<engine::report::Caps>,
    #[serde(default)]
    pub(super) tool_policy: Vec<engine::tool_policy::Callback>,
    pub(super) memory: Option<MemoryConfig>,
    pub(super) automatic_compaction: Option<engine::maintenance_rounds::Config>,
    pub(super) restored_memory: Option<engine::memory::Restored>,
    pub(super) caller_memory: Option<u32>,
    pub(super) caller_history: Option<u32>,
    pub(super) restored_history: Option<RestoredHistory>,
    pub(super) initialized_at: Option<String>,
    #[serde(default)]
    pub(super) history_limits: HistoryLimits,
    pub(super) images: Option<engine::history_log::Images>,
}

fn skill_controls<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Vec<String>, D::Error> {
    let controls = Vec::<Option<String>>::deserialize(input)?;
    Ok(controls
        .into_iter()
        .flatten()
        .filter(|name| crate::skill::tool_names::SKILL_TOOL_NAMES.contains(&name.as_str()))
        .collect())
}
