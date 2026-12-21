use super::{Fault, WireFault, compaction_cost};

pub(super) fn invalid_plan() -> WireFault {
    WireFault::Run(Fault::InvalidHistorySnapshot)
}

pub(super) fn cost_fault(fault: compaction_cost::Fault) -> WireFault {
    match fault {
        compaction_cost::Fault::Encoding(error) => error,
        compaction_cost::Fault::InvalidBlock | compaction_cost::Fault::Size => invalid_plan(),
    }
}

pub(super) fn plan_fault(fault: crate::run_engine::compaction_plan::Fault) -> WireFault {
    use crate::run_engine::compaction_plan::Fault as PlanFault;
    match fault {
        PlanFault::NoSavings { selected, checkpoint } => WireFault::Run(Fault::InvalidHistoryContent {
            message: format!(
                "compaction summary did not shrink selected context ({checkpoint} >= {selected} estimated tokens)"
            ),
        }),
        PlanFault::InvalidEstimate | PlanFault::InvalidHistory => invalid_plan(),
    }
}
