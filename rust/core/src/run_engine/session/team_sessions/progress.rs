//! Hold team-progress deadlines and delivery receipts without calling the host.
use super::MemberId;
use serde::{Deserialize, Serialize};

pub(super) mod projection;
pub(super) mod request;
mod timer;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
/// Identity assigned by the progress scheduler.
pub struct ScheduleId(pub u32);

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
/// Single-use identity for an armed timer or delivery.
pub struct Ticket(u32);

#[derive(Clone, Copy, Eq, PartialEq)]
enum Phase {
    Queued,
    Armed(Ticket),
    Publishing(Ticket),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
/// The final outcome of progress scheduling.
pub enum Stop {
    /// Stopped by the model.
    Requested,
    /// Stopped by the host.
    Host,
    /// The selected members finished.
    Settled,
    /// The lead invocation ended.
    RunEnded,
    /// The caller cancelled.
    Aborted,
    /// New input redirected the lead.
    Steered,
    /// The team closed.
    Closed,
    /// The duration limit was reached.
    MaxDuration,
    /// The report limit was reached.
    MaxReports,
    /// No relevant activity within the stall window.
    Stalled,
    /// Too many consecutive delivery failures.
    DeliveryFailed,
    /// A new request replaced the schedule.
    Replaced,
}

impl Stop {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::Host => "host",
            Self::Settled => "settled",
            Self::RunEnded => "run-ended",
            Self::Aborted => "aborted",
            Self::Steered => "steered",
            Self::Closed => "closed",
            Self::MaxDuration => "max-duration",
            Self::MaxReports => "max-reports",
            Self::Stalled => "stalled",
            Self::DeliveryFailed => "delivery-failed",
            Self::Replaced => "replaced",
        }
    }

    const fn blocks(self) -> bool {
        matches!(
            self,
            Self::Host
                | Self::DeliveryFailed
                | Self::Aborted
                | Self::Steered
                | Self::MaxDuration
                | Self::MaxReports
                | Self::Closed
        )
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, rename_all = "camelCase")]
/// Limits on lead-requested progress. Each must be between one and 2,147,483,647.
pub struct Limits {
    /// Minimum report interval, default 5,000 ms.
    pub min_interval_ms: u32,
    /// Maximum interval, default 600,000 ms.
    pub max_interval_ms: u32,
    /// Maximum total duration, default 1,800,000 ms.
    pub max_duration_ms: u32,
    /// Maximum successful reports, default 120.
    pub max_reports: u32,
    /// Intervals without activity before stopping, default three.
    pub stalled_intervals: u32,
    /// Minimum stall window, default 300,000 ms.
    pub stall_floor_ms: u32,
    /// Delivery failures in a row before stopping, default two.
    pub max_consecutive_failures: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            min_interval_ms: 5_000,
            max_interval_ms: 600_000,
            max_duration_ms: 1_800_000,
            max_reports: 120,
            stalled_intervals: 3,
            stall_floor_ms: 300_000,
            max_consecutive_failures: 2,
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Fault {
    InvalidLimits,
    Disabled,
    OutsideInvocation,
    Publishing,
    Blocked(Stop),
    Exhausted,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Targets {
    Everyone,
    Selected(Vec<MemberId>),
}

pub(super) enum Effect {
    Arm {
        schedule: ScheduleId,
        ticket: Ticket,
        delay_ms: f64,
    },
    Deliver {
        ticket: Ticket,
        frame: Frame,
    },
    Stop {
        reason: Stop,
        frame: Frame,
    },
}

#[derive(Clone)]
pub(super) struct Frame {
    pub(super) schedule: ScheduleId,
    pub(super) targets: Targets,
    pub(super) interval_ms: f64,
    pub(super) started_ms: f64,
    pub(super) reports_sent: u32,
}

struct Schedule {
    id: ScheduleId,
    interval: f64,
    admitted: f64,
    last_activity: f64,
    targets: Targets,
    next_ms: Option<f64>,
    failures: u32,
    phase: Phase,
}

struct Invocation {
    first_scheduled: Option<(f64, String)>,
    reports: u32,
    blocked: Option<Stop>,
}

impl Invocation {
    fn new() -> Self {
        Self {
            first_scheduled: None,
            reports: 0,
            blocked: None,
        }
    }
}

pub(super) struct Progress {
    enabled: bool,
    limits: Limits,
    invocation: Option<Invocation>,
    schedule: Option<Schedule>,
    previous: Option<(Frame, String, Stop)>,
    next: u32,
    next_ticket: u32,
}

#[derive(Clone, Copy)]
pub(super) struct Facts {
    pub(super) now: f64,
    pub(super) closed: bool,
    pub(super) cancelled: bool,
    pub(super) lead_alive: bool,
    pub(super) busy: bool,
}

impl Progress {
    pub(super) fn new(enabled: bool, limits: Limits) -> Result<Self, Fault> {
        let fields = [
            limits.min_interval_ms,
            limits.max_interval_ms,
            limits.max_duration_ms,
            limits.max_reports,
            limits.stalled_intervals,
            limits.stall_floor_ms,
            limits.max_consecutive_failures,
        ];
        if fields.into_iter().any(|value| !(1..=2_147_483_647).contains(&value))
            || limits.min_interval_ms > limits.max_interval_ms
        {
            return Err(Fault::InvalidLimits);
        }
        Ok(Self {
            enabled,
            limits,
            invocation: None,
            schedule: None,
            previous: None,
            next: 1,
            next_ticket: 0,
        })
    }

    pub(super) fn begin(&mut self) -> Option<Effect> {
        let old = self.stop(Stop::RunEnded);
        self.invocation = Some(Invocation::new());
        old
    }

    pub(super) fn finish(&mut self, (reason, busy): (Stop, bool)) -> Option<Effect> {
        let stopped = self.stop(if !busy && reason == Stop::RunEnded {
            Stop::Settled
        } else {
            reason
        });
        self.invocation = None;
        stopped
    }

    pub(super) fn configure(
        &mut self,
        interval_ms: f64,
        targets: Targets,
        (facts, at): (Facts, &str),
    ) -> Result<Vec<Effect>, Fault> {
        if !crate::tool::definition::positive_safe_integer(interval_ms) {
            return Err(Fault::InvalidLimits);
        }
        let interval = interval_ms.clamp(
            f64::from(self.limits.min_interval_ms),
            f64::from(self.limits.max_interval_ms),
        );
        if !self.enabled {
            return Err(Fault::Disabled);
        }
        let invocation = self.invocation.as_ref().ok_or(Fault::OutsideInvocation)?;
        if let Some(reason) = invocation.blocked {
            return Err(Fault::Blocked(reason));
        }
        if !facts.lead_alive || facts.closed || facts.cancelled {
            return Err(Fault::OutsideInvocation);
        }
        if let Some(current) = &self.schedule {
            if matches!(current.phase, Phase::Publishing(_)) {
                return Err(Fault::Publishing);
            }
            if current.interval == interval
                && matches!((&current.targets, &targets), (Targets::Everyone, Targets::Everyone))
            {
                return Ok(Vec::new());
            }
        }
        let id = ScheduleId(self.next);
        self.next = self.next.checked_add(1).ok_or(Fault::Exhausted)?;
        let previous = self.stop(Stop::Replaced);
        let invocation = self.invocation.as_mut().ok_or(Fault::OutsideInvocation)?;
        let (started, _) = invocation.first_scheduled.get_or_insert_with(|| (facts.now, at.into()));
        let started = *started;
        self.schedule = Some(Schedule {
            id,
            interval,
            admitted: facts.now,
            last_activity: facts.now,
            targets,
            next_ms: None,
            failures: 0,
            phase: Phase::Queued,
        });
        let next = if !facts.busy && matches!(self.targets(), Some(Targets::Selected(_))) {
            self.stop(Stop::Settled)
        } else {
            self.arm(started, facts.now)?
        };
        Ok(previous.into_iter().chain(next).collect())
    }

    pub(super) fn stop(&mut self, reason: Stop) -> Option<Effect> {
        if let Some(invocation) = &mut self.invocation
            && reason.blocks()
            && invocation.blocked.is_none()
        {
            invocation.blocked = Some(reason);
        }
        let schedule = self.schedule.take()?;
        let invocation = self.invocation.as_ref()?;
        let (started_ms, started_at) = invocation.first_scheduled.as_ref()?;
        let frame = schedule.frame(*started_ms, invocation.reports);
        self.previous = Some((frame.clone(), started_at.clone(), reason));
        Some(Effect::Stop { reason, frame })
    }

    pub(super) fn enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn invocation_active(&self) -> bool {
        self.invocation.is_some()
    }

    pub(super) fn delivering(&self, ticket: Ticket) -> bool {
        self.schedule
            .as_ref()
            .is_some_and(|active| active.phase == Phase::Publishing(ticket))
    }

    pub(super) fn targets(&self) -> Option<&Targets> {
        self.schedule.as_ref().map(|schedule| &schedule.targets)
    }

    pub(super) fn view(&self) -> Option<View<'_>> {
        if let Some((schedule, invocation)) = self.schedule.as_ref().zip(self.invocation.as_ref()) {
            let (started_ms, started_at) = invocation.first_scheduled.as_ref()?;
            return Some(View {
                frame: schedule.frame(*started_ms, invocation.reports),
                started_at,
                reason: None,
                next_ms: schedule.next_ms,
            });
        }
        let (frame, at, reason) = self.previous.as_ref()?;
        Some(View {
            frame: frame.clone(),
            started_at: at,
            reason: Some(*reason),
            next_ms: None,
        })
    }

    pub(super) fn activity(&mut self, member: MemberId, now: f64) {
        let Some(schedule) = &mut self.schedule else { return };
        if member == MemberId::LEAD
            || matches!(&schedule.targets, Targets::Everyone)
            || matches!(&schedule.targets, Targets::Selected(targets) if targets.contains(&member))
        {
            schedule.last_activity = now;
        }
    }
}

pub(super) struct View<'a> {
    pub(super) frame: Frame,
    pub(super) started_at: &'a str,
    pub(super) reason: Option<Stop>,
    pub(super) next_ms: Option<f64>,
}

impl Schedule {
    fn frame(&self, started_ms: f64, reports_sent: u32) -> Frame {
        Frame {
            schedule: self.id,
            targets: self.targets.clone(),
            interval_ms: self.interval,
            started_ms,
            reports_sent,
        }
    }
}

#[cfg(test)]
mod tests;
