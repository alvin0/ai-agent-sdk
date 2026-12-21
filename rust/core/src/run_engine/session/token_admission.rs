use super::Active;
use crate::run_engine::report::ModelRecord;

impl Active {
    pub(super) fn charge_tokens(&mut self, report: Option<&ModelRecord>) {
        if let Some((budget, report)) = self.token_budget.as_mut().zip(report) {
            self.run.token_stop = budget.record(report);
            self.run.report_reserve_reached = budget.reserve_reached();
            if let Some(reminder) = budget.reminder() {
                self.run.pending_token_reminder = Some(reminder);
            }
        }
    }
}
