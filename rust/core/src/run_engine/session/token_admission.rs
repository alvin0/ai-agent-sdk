use super::Active;
use crate::run_engine::{Step, report::ModelRecord, wire::WireFault};

impl Active {
    /// Count a model call that ended. A step means that the run ends too.
    pub(super) fn exceeds_caps(&mut self, report: Option<&ModelRecord>) -> Result<Option<Step>, WireFault> {
        self.run.ledger.finish_model(self.model_calls.len(), report);
        let mut step = Step::default();
        if !self.run.keep_caps(&mut step) {
            return Ok(None);
        }
        let step = self.run.publish_with_notices(step).map_err(WireFault::Run)?;
        Ok(Some(step))
    }

    pub(super) fn charge_tokens(&mut self, report: Option<&ModelRecord>) {
        if let Some(report) = report {
            self.run.charge_budget(|budget| budget.record(report));
        }
    }
}
