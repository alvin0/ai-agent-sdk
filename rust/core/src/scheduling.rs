//! Portable scheduling decisions for model-issued and nested tool calls.

use core::fmt;

/// Preparation outcome reported by the host, which owns callback invocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum ScheduleMode {
    Unprepared = 0,
    Exclusive = 1,
    Parallel = 2,
}

#[derive(Debug)]
pub struct InvalidScheduleMode;

impl fmt::Display for InvalidScheduleMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid tool scheduling mode")
    }
}

impl core::error::Error for InvalidScheduleMode {}

impl TryFrom<f64> for ScheduleMode {
    type Error = InvalidScheduleMode;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        match value {
            0.0 => Ok(Self::Unprepared),
            1.0 => Ok(Self::Exclusive),
            2.0 => Ok(Self::Parallel),
            _ => Err(InvalidScheduleMode),
        }
    }
}

/// The next host operation. Parallel bodies may overlap within one segment,
/// but the host commits each segment in model order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum ScheduleAction {
    Done = 0,
    Prepare = 1,
    RunExclusive = 2,
    StartParallel = 3,
    CommitParallel = 4,
}

/// Decide whether to prepare, start, or commit the next call or segment.
///
/// Numeric limits use the same range as the SDK's JavaScript numbers. The
/// host passes a validated positive integer for `limit` and exact counts for
/// `started` and `remaining`.
#[must_use]
pub fn tool_schedule_action(mode: ScheduleMode, started: f64, remaining: f64, limit: f64) -> ScheduleAction {
    if started > 0.0 && (remaining == 0.0 || started >= limit || mode == ScheduleMode::Exclusive) {
        return ScheduleAction::CommitParallel;
    }
    if remaining == 0.0 {
        return ScheduleAction::Done;
    }
    match mode {
        ScheduleMode::Unprepared => ScheduleAction::Prepare,
        ScheduleMode::Exclusive => ScheduleAction::RunExclusive,
        ScheduleMode::Parallel => ScheduleAction::StartParallel,
    }
}

/// A ticket for an admitted operation. Only the first confirmation or release has an effect.
pub struct ToolReservation {
    exempt: bool,
    open: std::cell::Cell<bool>,
}

impl ToolReservation {
    /// Capture the exemption at reservation time, before the authorization callbacks.
    pub fn new(exempt: bool) -> Self {
        Self {
            exempt,
            open: std::cell::Cell::new(true),
        }
    }

    /// Whether confirming this ticket will charge the budget.
    pub fn budgeted(&self) -> bool {
        !self.exempt
    }

    /// Commit a start or release the reservation. Later settlements are ignored.
    pub fn settle(&self, confirmed: bool) -> Option<bool> {
        self.open.replace(false).then_some(confirmed)
    }
}

/// Shared budget across sibling and nested calls. Authorization reserves room
/// and actual dispatch converts a reservation to spent budget.
#[derive(Debug)]
pub struct ToolAdmission {
    ceiling: f64,
    spent: f64,
    reserved: f64,
}

impl ToolAdmission {
    #[must_use]
    pub fn new(ceiling: f64) -> Self {
        // Preserve the host's numeric semantics, including NaN (unbounded).
        let ceiling = if ceiling < 0.0 { 0.0 } else { ceiling };
        Self {
            ceiling,
            spent: 0.0,
            reserved: 0.0,
        }
    }

    /// Try to reserve permission to run one tool body.
    pub fn reserve(&mut self, exempt: bool) -> bool {
        self.ticket(exempt).is_some()
    }

    /// Reserve room once. Only a non-exempt ticket will charge the step.
    pub fn ticket(&mut self, exempt: bool) -> Option<ToolReservation> {
        let ticket = ToolReservation::new(exempt);
        if ticket.budgeted() {
            if self.spent + self.reserved >= self.ceiling {
                return None;
            }
            self.reserved += 1.0;
        }
        Some(ticket)
    }

    /// Report exactly one settlement for each successful reservation.
    pub fn settle(&mut self, exempt: bool, confirmed: bool) {
        if exempt || self.reserved == 0.0 {
            return;
        }
        self.reserved -= 1.0;
        if confirmed {
            self.spent += 1.0;
        }
    }

    #[must_use]
    pub fn budgeted(&self) -> f64 {
        self.spent
    }
}

#[cfg(test)]
mod tests {
    use super::{ScheduleAction, ScheduleMode, ToolAdmission, tool_schedule_action};

    #[test]
    fn schedules_preparation_serial_dispatch_and_parallel_segment_boundaries() {
        use ScheduleAction::{CommitParallel, Done, Prepare, RunExclusive, StartParallel};
        use ScheduleMode::{Exclusive, Parallel, Unprepared};
        let scenarios = [
            (Unprepared, 0.0, 0.0, Done),
            (Unprepared, 0.0, 4.0, Prepare),
            (Exclusive, 0.0, 4.0, RunExclusive),
            (Parallel, 0.0, 4.0, StartParallel),
            (Unprepared, 1.0, 3.0, Prepare),
            (Exclusive, 1.0, 3.0, CommitParallel),
            (Parallel, 1.0, 3.0, StartParallel),
            (Unprepared, 2.0, 2.0, CommitParallel),
            (Unprepared, 1.0, 0.0, CommitParallel),
        ];
        for (mode, started, remaining, expected) in scenarios {
            assert_eq!(tool_schedule_action(mode, started, remaining, 2.0), expected);
        }
    }

    #[test]
    fn repeated_confirmation_never_charges_a_sibling() -> Result<(), &'static str> {
        let mut step = ToolAdmission::new(2.0);
        let held = step.ticket(false).ok_or("ticket")?;
        let second = step.ticket(false).ok_or("second")?;
        for confirm in [true, false, true] {
            if let Some(started) = held.settle(confirm) {
                step.settle(!held.budgeted(), started);
            }
        }
        assert_eq!(step.budgeted(), 1.0);
        assert!(step.ticket(false).is_none());
        if let Some(started) = second.settle(false) {
            step.settle(!second.budgeted(), started);
        }
        assert!(step.ticket(false).is_some());
        Ok(())
    }

    #[test]
    fn reserves_budget_until_confirmed_or_released() {
        let mut admission = ToolAdmission::new(2.0);
        assert!(admission.reserve(false));
        assert!(admission.reserve(false));
        assert!(!admission.reserve(false));
        admission.settle(false, false);
        assert!(admission.reserve(false));
        admission.settle(false, true);
        assert_eq!(admission.budgeted(), 1.0);
        assert!(!admission.reserve(false));
        assert!(admission.reserve(true));
        admission.settle(true, true);
        assert_eq!(admission.budgeted(), 1.0);
    }

    #[test]
    fn preserves_javascript_budget_limits() {
        for limit in [f64::INFINITY, f64::NAN, f64::from(u32::MAX) + 1.0] {
            let mut admission = ToolAdmission::new(limit);
            assert!(admission.reserve(false));
        }
        let mut negative = ToolAdmission::new(-1.0);
        assert!(!negative.reserve(false));
        let mut fractional = ToolAdmission::new(0.5);
        assert!(fractional.reserve(false));
        assert!(!fractional.reserve(false));
    }
}
