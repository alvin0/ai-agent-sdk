//! Configure direct turns and individual overrides without mutating sibling sessions.
use super::SessionBuilder;
use crate::{AutoLimit, TurnFinalize};
use std::sync::Arc;

impl SessionBuilder {
    /// Remove one inherited or locally supplied ceiling. The other limits and warnings are preserved.
    /// A later explicit value in [Self::limits] takes precedence.
    pub fn automatic_limit(mut self, limit: AutoLimit) -> Self {
        self.options.limits.automatic(limit);
        Arc::make_mut(&mut self.agent.definition).limits.automatic(limit);
        self
    }

    /// Override the default remaining-call reminders. Pass an empty list to disable them.
    pub fn tool_budget_remind_at(mut self, thresholds: impl IntoIterator<Item = u32>) -> Self {
        Arc::make_mut(&mut self.agent.definition).tool_budget_remind_at = Some(thresholds.into_iter().collect());
        self
    }

    /// Review a forced answer within the configured finalization steps. No review by default.
    /// Deep mode uses its own confirmation protocol.
    pub fn finalize(mut self, review: TurnFinalize) -> Self {
        Arc::make_mut(&mut self.agent.definition).finalize = Some(review);
        self
    }
}
