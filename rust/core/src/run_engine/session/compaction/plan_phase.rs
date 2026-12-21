//! Admit pressure before pruning and reuse the estimate when the projection is untouched.
use super::{CompactionTrigger, JsonSession, Plan, Request, compaction_cost, cost_fault, invalid_plan, plan_fault};
use crate::{
    memory::{CompactionBudgetInput, resolve_compaction_budget},
    run_engine::{compaction_plan::Row, wire::WireFault},
};

pub(super) struct Estimate {
    total: f64,
    row_costs: Vec<f64>,
    memory: bool,
}

impl Estimate {
    pub(super) fn triggered(&self, request: &Request) -> bool {
        request.trigger != CompactionTrigger::Pressure
            || resolve_compaction_budget(self.budget(request)).is_some_and(|[threshold, _]| self.total >= threshold)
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
    pub(super) fn request_estimate(&self, request: &Request) -> Result<Estimate, WireFault> {
        let memory = self.compaction_memory(&request.id)?;
        let messages = memory
            .iter()
            .chain(self.log.surface().map(|row| row.message))
            .collect::<Vec<_>>();
        let row_costs =
            compaction_cost::measure(request.system.as_deref(), &messages, &request.tools).map_err(cost_fault)?;
        let total = row_costs.first().copied().ok_or_else(invalid_plan)?;
        Ok(Estimate {
            total,
            row_costs,
            memory: memory.is_some(),
        })
    }

    pub(super) fn compaction_plan(&self, request: &Request, estimate: Estimate) -> Result<Option<Plan>, WireFault> {
        let rows = self
            .log
            .surface()
            .zip(estimate.row_costs.iter().skip(1 + usize::from(estimate.memory)))
            .map(|(row, &input_tokens)| Row {
                sequence: row.seq,
                message: row.message,
                input_tokens,
            })
            .collect::<Vec<_>>();
        Plan::select(request.trigger, &rows, estimate.budget(request)).map_err(plan_fault)
    }
}
