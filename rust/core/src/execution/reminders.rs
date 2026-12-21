//! One notification per crossed threshold or subsequent soft-budget window.

/// Input from the turn's configured budget and its delivery counters.
pub struct ToolReminderBudget {
    pub limit: f64,
    pub used: f64,
    pub sent: f64,
    pub overdue_sent: f64,
    pub hard_limit: bool,
}

impl ToolReminderBudget {
    /// A positive cursor selects a near-limit notice. An overdue soft-limit
    /// window returns a negative cursor. Zero leaves the host counters alone.
    #[must_use]
    pub fn next_cursor(&self, thresholds: &[f64]) -> f64 {
        if self.used < self.limit {
            let remaining = self.limit - self.used;
            let crossed = thresholds
                .iter()
                .filter(|threshold| remaining <= **threshold)
                .fold(0.0, |n, _| n + 1.0);
            if crossed > self.sent { crossed } else { 0.0 }
        } else if !self.hard_limit && self.used >= self.limit {
            let window = (self.used / self.limit).floor();
            if window > self.overdue_sent { -window } else { 0.0 }
        } else {
            0.0
        }
    }

    #[must_use]
    pub(crate) fn notice(&self, cursor: f64) -> Option<String> {
        let mut maximum = ryu_js::Buffer::new();
        let maximum = maximum.format(self.limit);
        let mut value = ryu_js::Buffer::new();
        if cursor > 0.0 {
            let remaining = value.format(self.limit - self.used);
            let continuation = if self.hard_limit {
                concat!(
                    "verification. When the budget runs out no further work call will run, ",
                    "so finish with what you can still verify.",
                )
            } else {
                "verification. Past the budget you are expected to be wrapping up, not opening new lines of work."
            };
            return Some(format!(
                concat!(
                    "Tool budget: {} of {} calls remain in this turn. Stop broad exploration, ",
                    "make the necessary edits, and reserve calls for {}",
                ),
                remaining, maximum, continuation,
            ));
        }
        if cursor < 0.0 {
            let used = value.format(self.used);
            return Some(format!(
                concat!(
                    "Tool budget spent: {} calls made against a budget of {}. Do not start new substantive work. ",
                    "Finish what is in flight, verify what you can, and answer — ",
                    "stating plainly what is unverified or unfinished.",
                ),
                used, maximum,
            ));
        }
        None
    }
}

/// The host keeps four mutable scalar facts in front of its immutable thresholds.
#[must_use]
pub fn tool_reminder_cursor(values: &[f64], hard_limit: bool) -> Option<f64> {
    let (&[limit, used, sent, overdue_sent], thresholds) = values.split_first_chunk::<4>()?;
    let budget = ToolReminderBudget {
        limit,
        used,
        sent,
        overdue_sent,
        hard_limit,
    };
    Some(budget.next_cursor(thresholds))
}

/// Number of crossed aggregate-token thresholds when a new reminder is due.
#[must_use]
pub fn token_reminder_cursor(limit: f64, used: f64, sent: f64) -> f64 {
    let crossed = [0.5, 0.75, 0.9]
        .iter()
        .filter(|ratio| used >= limit * **ratio)
        .fold(0.0, |n, _| n + 1.0);
    if crossed > sent { crossed } else { 0.0 }
}

/// A turn must have done some work before it may emit its one near-limit notice.
/// The host samples the remaining work only when the first sample qualifies.
pub fn step_reminder_due<E>(work_steps: f64, remaining: impl FnOnce() -> Result<f64, E>) -> Result<bool, E> {
    if work_steps > 0.0 {
        return remaining().map(|remaining| remaining <= 2.0);
    }
    Ok(false)
}

pub(crate) fn token_notice(limit: f64, used: f64, cursor: f64) -> String {
    let mut remaining = ryu_js::Buffer::new();
    let left = remaining.format((limit - used).max(0.0));
    let mut maximum_buffer = ryu_js::Buffer::new();
    let maximum = maximum_buffer.format(limit);
    let action = if cursor >= 2.0 {
        "Stop broad exploration."
    } else {
        "Prioritize outstanding verification and reporting."
    };
    format!(
        "Token budget: {left} of {maximum} aggregate tokens remain. Each request also spends input tokens \
             on the accumulated context. {action} Reserve capacity for the required self-check, honest todo \
             reconciliation and substantive final report. State unavailable evidence and unfinished work; \
             do not claim it is verified. No extra model call is allowed after the hard token limit."
    )
}

pub(crate) fn step_notice(remaining: u64) -> String {
    format!(
        concat!(
            "{} work steps remain. Finish essential verification, update any task list honestly, ",
            "and submit the result if required. Summarize findings, evidence, and unfinished work; ",
            "do not start new exploration.",
        ),
        remaining,
    )
}

#[cfg(test)]
mod tests {
    use super::{step_reminder_due, token_reminder_cursor, tool_reminder_cursor};

    #[test]
    fn step_reminder_reads_remaining_work_only_after_progress() {
        assert_eq!(step_reminder_due(0.0, || Err::<f64, _>("unused")), Ok(false));
        assert_eq!(step_reminder_due(f64::NAN, || Err::<f64, _>("unused")), Ok(false));
        assert_eq!(step_reminder_due(1.0, || Ok::<_, ()>(2.0)), Ok(true));
        assert_eq!(step_reminder_due(1.0, || Ok::<_, ()>(2.01)), Ok(false));
        assert_eq!(
            step_reminder_due(1.0, || Err::<f64, _>("host callback")),
            Err("host callback")
        );
    }

    #[test]
    fn collapses_crossed_thresholds_and_counts_whole_overdue_windows() {
        let cursor =
            |used, sent, overdue, hard| tool_reminder_cursor(&[10.0, used, sent, overdue, 8.0, 4.0, 4.0], hard);
        assert_eq!(cursor(2.0, 0.0, 0.0, true), Some(1.0));
        assert_eq!(cursor(6.0, 1.0, 0.0, true), Some(3.0));
        assert_eq!(cursor(8.0, 3.0, 0.0, false), Some(0.0));
        assert_eq!(cursor(10.0, 3.0, 0.0, true), Some(0.0));
        assert_eq!(cursor(10.0, 3.0, 0.0, false), Some(-1.0));
        assert_eq!(cursor(19.0, 3.0, 1.0, false), Some(0.0));
        assert_eq!(cursor(30.0, 3.0, 1.0, false), Some(-3.0));
        assert_eq!(tool_reminder_cursor(&[], false), None);
    }

    #[test]
    fn aggregate_usage_can_cross_several_thresholds_in_one_report() {
        assert_eq!(token_reminder_cursor(100.0, 49.0, 0.0), 0.0);
        assert_eq!(token_reminder_cursor(100.0, 50.0, 0.0), 1.0);
        assert_eq!(token_reminder_cursor(100.0, 75.0, 1.0), 2.0);
        assert_eq!(token_reminder_cursor(100.0, 91.0, 0.0), 3.0);
        assert_eq!(token_reminder_cursor(100.0, 92.0, 3.0), 0.0);
    }
}
