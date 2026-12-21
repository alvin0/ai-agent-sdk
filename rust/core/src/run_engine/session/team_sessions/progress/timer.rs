//! Accept one generation-checked timer or observer delivery receipt.
use super::{Effect, Facts, Fault, Phase, Progress, Schedule, Stop, Targets, Ticket};

impl Progress {
    pub(in crate::run_engine::session::team_sessions) fn tick(
        &mut self,
        ticket: Ticket,
        facts: Facts,
    ) -> Result<Option<Effect>, Fault> {
        let Some(active) = self
            .schedule
            .as_ref()
            .filter(|active| active.phase == Phase::Armed(ticket))
        else {
            return Ok(None);
        };
        let invocation = self.invocation.as_ref().ok_or(Fault::OutsideInvocation)?;
        let started = invocation.first_scheduled.as_ref().ok_or(Fault::OutsideInvocation)?.0;
        let elapsed = facts.now - started;
        let stop = self.tick_stop(active, &facts, elapsed);
        if let Some(stop) = stop {
            return Ok(self.stop(stop));
        }
        if facts.busy {
            let reports_sent = invocation.reports.checked_add(1).ok_or(Fault::Exhausted)?;
            let receipt = self.allocate_ticket()?;
            let current = self.schedule.as_mut().ok_or(Fault::OutsideInvocation)?;
            current.phase = Phase::Publishing(receipt);
            current.next_ms = None;
            return Ok(Some(Effect::Deliver {
                ticket: receipt,
                frame: current.frame(started, reports_sent),
            }));
        }
        self.arm(started, facts.now)
    }

    fn tick_stop(&self, active: &Schedule, facts: &Facts, elapsed: f64) -> Option<Stop> {
        if facts.closed {
            return Some(Stop::Closed);
        }
        if facts.cancelled {
            return Some(Stop::Aborted);
        }
        if !facts.lead_alive {
            return Some(Stop::RunEnded);
        }
        if elapsed >= f64::from(self.limits.max_duration_ms) {
            return Some(Stop::MaxDuration);
        }
        if !facts.busy && matches!(active.targets, Targets::Selected(_)) {
            return Some(Stop::Settled);
        }
        let inactivity = facts.now - active.last_activity.max(active.admitted);
        let threshold =
            (f64::from(self.limits.stalled_intervals) * active.interval).max(f64::from(self.limits.stall_floor_ms));
        (inactivity >= threshold).then_some(Stop::Stalled)
    }

    pub(in crate::run_engine::session::team_sessions) fn acknowledged(
        &mut self,
        ticket: Ticket,
        (delivered, now): (bool, f64),
    ) -> Result<Option<Effect>, Fault> {
        let Some(current) = self
            .schedule
            .as_mut()
            .filter(|current| current.phase == Phase::Publishing(ticket))
        else {
            return Ok(None);
        };
        let invocation = self.invocation.as_mut().ok_or(Fault::OutsideInvocation)?;
        let started = invocation.first_scheduled.as_ref().ok_or(Fault::OutsideInvocation)?.0;
        current.phase = Phase::Queued;
        if delivered {
            current.failures = 0;
            invocation.reports = invocation.reports.checked_add(1).ok_or(Fault::Exhausted)?;
            if invocation.reports == self.limits.max_reports {
                return Ok(self.stop(Stop::MaxReports));
            }
        } else {
            current.failures = current.failures.checked_add(1).ok_or(Fault::Exhausted)?;
            if current.failures == self.limits.max_consecutive_failures {
                return Ok(self.stop(Stop::DeliveryFailed));
            }
        }
        self.arm(started, now)
    }

    fn allocate_ticket(&mut self) -> Result<Ticket, Fault> {
        let ticket = Ticket(self.next_ticket);
        self.next_ticket = self.next_ticket.checked_add(1).ok_or(Fault::Exhausted)?;
        Ok(ticket)
    }

    pub(super) fn arm(&mut self, started: f64, now: f64) -> Result<Option<Effect>, Fault> {
        let ticket = self.allocate_ticket()?;
        let Some(schedule) = self.schedule.as_mut() else {
            return Ok(None);
        };
        schedule.phase = Phase::Armed(ticket);
        let delay_ms = crate::interop::team_progress_delay(
            schedule.interval,
            now - started,
            f64::from(self.limits.max_duration_ms),
        );
        schedule.next_ms = Some(now + delay_ms);
        Ok(Some(Effect::Arm {
            schedule: schedule.id,
            ticket,
            delay_ms,
        }))
    }
}
