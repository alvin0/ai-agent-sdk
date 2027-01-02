//! Admit pressure before pruning and reuse the estimate when the projection is untouched.
use super::{
    CompactionTrigger, JsonSession, Message, Plan, Request, compaction_cost, cost_fault, invalid_plan, plan_fault,
};
use crate::{
    memory::{CompactionBudgetInput, resolve_compaction_budget},
    run_engine::{compaction_plan::Row, wire::WireFault},
};
use std::sync::Arc;

pub(super) struct Estimate {
    total: f64,
    row_costs: Vec<f64>,
    /// The task memory, if there is some, and then the surface. These messages
    /// have the images that the next request has.
    messages: Vec<Arc<Message>>,
    pinned: usize,
    sequences: Vec<crate::run_engine::history_surface::Sequence>,
}

impl Estimate {
    pub(super) fn triggered(&self, request: &Request, session: &mut JsonSession) -> bool {
        if request.trigger != CompactionTrigger::Pressure {
            return true;
        }
        let threshold = resolve_compaction_budget(self.budget(request)).map(|[limit, _]| limit);
        if let Some(state) = session
            .active
            .as_mut()
            .and_then(|active| active.run.maintenance.as_mut())
        {
            let fixed = self.total - self.row_costs.iter().skip(1).sum::<f64>();
            let memory = session
                .memory_policy
                .map_or(0., |p| crate::run_engine::option_number(p.max_injected_chars) + 16.);
            let valid = request.limits.context.is_some()
                && request.tools.is_empty()
                && request.provider == session.config.provider
                && request.model == session.config.model;
            let margin = threshold.filter(|_| valid).map(|limit| limit - fixed - memory);
            state.pressure_window.remember(margin);
        }
        !crate::memory::compactor::below_pressure(self.total, threshold, true)
    }

    /// What a summary of this plan reads.
    pub(super) fn selected(&self, plan: &Plan) -> Vec<&Arc<Message>> {
        let count = self.pinned + plan.shadowed().len();
        self.messages.iter().take(count).collect()
    }

    fn budget(&self, request: &Request) -> CompactionBudgetInput {
        let limits = &request.limits;
        CompactionBudgetInput {
            context: limits.context.map(|[context, reserved]| (context, reserved)),
            max_input_tokens: limits.max_input_tokens,
            threshold_ratio: limits.threshold_ratio,
            retain_tokens: limits.retain_tokens,
            retain_ratio: limits.retain_ratio,
            total_tokens: self.total,
        }
    }
}

impl JsonSession {
    pub(super) fn prune_history(&mut self, request: &Request) -> Result<bool, WireFault> {
        let mut writes = Vec::new();
        for row in self.log.surface() {
            let event = self.log.event_at(row.seq).ok_or(invalid_plan())?;
            let pruned =
                crate::run_engine::compaction_prune::prune(event, row.seq, request.max_tool_result_chars, &request.id)
                    .map_err(WireFault::Run)?;
            writes.extend(pruned.into_iter().flatten());
        }
        if writes.is_empty() {
            return Ok(false);
        }
        self.log.append_batch(writes)?;
        self.history = self.log.messages().cloned().collect();
        self.sync_compacted_history();
        Ok(true)
    }

    pub(super) fn request_estimate(&self, request: &Request) -> Result<Estimate, WireFault> {
        let memory = self.compaction_memory(&request.id)?;
        let surface = self.log.caller_surface()?;
        let sequences = surface.iter().map(|row| row.seq).collect();
        let mut messages = memory
            .iter()
            .chain(&request.pins)
            .cloned()
            .chain(surface.into_iter().map(|row| row.message))
            .collect::<Vec<_>>();
        self.log.show_requested_images(&mut messages).map_err(WireFault::Run)?;
        let row_costs =
            compaction_cost::measure(request.system.as_deref(), &messages, &request.tools).map_err(cost_fault)?;
        let total = row_costs.first().copied().ok_or_else(invalid_plan)?;
        Ok(Estimate {
            total,
            sequences,
            row_costs,
            messages,
            pinned: request.pins.len() + usize::from(memory.is_some()),
        })
    }

    pub(super) fn compaction_plan(&self, request: &Request, estimate: &Estimate) -> Result<Option<Plan>, WireFault> {
        let pinned = estimate.pinned;
        let costs = estimate.row_costs.iter().skip(1 + pinned);
        let rows = estimate
            .sequences
            .iter()
            .zip(estimate.messages.iter().skip(pinned).zip(costs))
            .map(|(row, (message, &input_tokens))| Row {
                sequence: *row,
                message,
                input_tokens,
            })
            .collect::<Vec<_>>();
        Plan::select(request.trigger, &rows, estimate.budget(request)).map_err(plan_fault)
    }
}
