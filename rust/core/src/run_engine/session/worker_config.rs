use super::SessionConfig;

/// Outside basic mode a worker can submit a final report after its last ordinary step.
/// A managed lead does not inherit this extension.
pub(super) fn default_finalize_steps(lead: bool) -> u8 {
    if lead { 0 } else { 2 }
}

impl SessionConfig {
    pub(super) fn worker_finalization(&mut self, requested: Option<u8>) {
        if self.mode != crate::run_engine::deep::Mode::Basic {
            self.finalize_steps = requested.unwrap_or_else(|| default_finalize_steps(false));
        }
    }

    pub(super) fn copy_for_worker(&self, initialized_at: String) -> Self {
        Self {
            mode: self.mode,
            provider: self.provider.clone(),
            model: self.model.clone(),
            project_inputs: self.project_inputs,
            max_parallel: self.max_parallel,
            max_turns: self.max_turns,
            guard_limits: self.guard_limits,
            max_turn_duration_ms: self.max_turn_duration_ms,
            finalize_steps: self.finalize_steps,
            finalize_tools: None,
            user_input: self.user_input,
            max_tool_calls: self.max_tool_calls,
            tool_budget_remind_at: self.tool_budget_remind_at.clone(),
            final_report_reserve_tokens: self.final_report_reserve_tokens,
            external_accounting: false,
            max_total_tokens: self.max_total_tokens,
            max_tool_result_bytes: self.max_tool_result_bytes,
            max_tool_duration: self.max_tool_duration,
            max_tool_result_tokens: self.max_tool_result_tokens,
            spill_tool_output: self.spill_tool_output,
            tool_budget_policy: self.tool_budget_policy,
            tools: self.tools.clone(),
            managed_skill_tools: self.managed_skill_tools.clone(),
            lifecycle: self.lifecycle.clone(),
            lifecycle_resumed: false,
            context_sections: self.context_sections.clone(),
            legacy_tool_errors: self.legacy_tool_errors,
            custom_tool_errors: self.custom_tool_errors,
            use_tool_scheduler: self.use_tool_scheduler,
            hooks: self.hooks,
            hook_timing: self.hook_timing,
            model_limits: self.model_limits,
            approval_broker: self.approval_broker,
            usage_policy: self.usage_policy,
            ledger_limits: self.ledger_limits,
            tool_policy: self.tool_policy.clone(),
            memory: self.memory.clone(),
            automatic_compaction: self.automatic_compaction,
            restored_memory: None,
            restored_history: None,
            caller_memory: None,
            caller_history: None,
            initialized_at: Some(initialized_at),
            history_limits: self.history_limits.clone(),
            images: self.images.clone(),
        }
    }
}
