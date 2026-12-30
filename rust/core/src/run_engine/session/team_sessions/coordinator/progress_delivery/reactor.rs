//! Typed progress effects. Timer and delivery tickets participate in the same
//! state machine as the wire adapter, including stale acknowledgements.
use super::super::super::progress::projection::TeamProgressEvent;
use super::{Action, Coordinator, ScheduleId, Stamp, Stop, Ticket};
use std::time::Duration;

/// The current or most recently stopped progress schedule.
#[derive(Clone, Debug)]
pub struct TeamProgressState {
    /// False until started, and after stopping.
    pub active: bool,
    /// Accepted interval in milliseconds. Absent before first use.
    pub interval_ms: Option<f64>,
    /// Selected members. Absent before first use.
    pub targets: Option<Vec<String>>,
    /// Original start time in ISO 8601, absent before first use.
    pub started_at: Option<String>,
    /// Number of successfully acknowledged reports. Initially zero.
    pub reports_sent: u32,
    /// Time remaining until the next scheduled report. Absent when disarmed.
    pub next_in: Option<Duration>,
    /// Why scheduling ended, absent while active or before first use.
    pub reason: Option<Stop>,
}

/// A timer or delivery required of the host.
pub enum ProgressEffect {
    /// Replace the outstanding timer.
    Arm(ScheduleId, Ticket, Duration),
    /// Cancel this schedule's timer and optionally deliver the final update.
    Disarm(ScheduleId, Option<TeamProgressEvent>),
    /// Deliver to the observers and report their success.
    Deliver(Ticket, TeamProgressEvent),
}

/// A host fact for the scheduler. Replaced timers and stale receipts are ignored.
pub enum ProgressReceipt {
    /// The host timer fired.
    Timer(Ticket),
    /// Whether every observer accepted this report.
    Delivered(Ticket, bool),
    /// A request to stop.
    Stop(Stop),
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn take_progress_effects(&mut self) -> Vec<ProgressEffect> {
        let output = std::mem::take(&mut self.progress_driver.output);
        self.progress_actions(&output)
            .into_iter()
            .map(|action| match action {
                Action::Arm {
                    schedule,
                    ticket,
                    delay_ms,
                } => ProgressEffect::Arm(schedule, ticket, duration(delay_ms)),
                Action::Disarm { schedule, event } => ProgressEffect::Disarm(schedule, event.map(Into::into)),
                Action::Deliver { ticket, event } => ProgressEffect::Deliver(ticket, event.into()),
            })
            .collect()
    }

    pub(in crate::run_engine::session::team_sessions) fn progress_state(&self, stamp: &Stamp) -> TeamProgressState {
        let view = self.progress_view(stamp, 0.0);
        TeamProgressState {
            active: view.active,
            reports_sent: view.reports_sent,
            interval_ms: view.interval_ms,
            targets: view.targets.map(|rows| rows.into_iter().map(str::to_owned).collect()),
            started_at: view.started_at.map(str::to_owned),
            next_in: view.next_at_ms.map(duration),
            reason: view.reason,
        }
    }
}

fn duration(ms: f64) -> Duration {
    Duration::from_secs_f64(ms.max(0.0) / 1000.0)
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn start_observer(&mut self) {
        self.progress_driver.observing = true;
        self.timeline.listen(true);
        self.timeline.member_attached(self.lead_view(false).attachment());
    }
}
