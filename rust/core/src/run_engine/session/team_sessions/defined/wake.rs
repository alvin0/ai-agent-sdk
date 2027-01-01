//! A single cancellation owner and absolute deadline cover admission, execution and final delivery.
use super::super::resident::CleanupDeadline;
use super::{AgentTeamEvent, Cancel, Connected, Error, Local, Moment, TeamObserver};
use std::time::Duration;

/// The host races admission and execution against the same operation deadline.
#[derive(Clone)]
pub struct WakeTask {
    /// Cancelled by the team without affecting the direct run that may own the port.
    pub stop: Cancel,
    /// Deadline relative to the team clock, absent by default.
    pub deadline: Option<Duration>,
}

pub(super) struct Lease {
    task: WakeTask,
    done: Cancel,
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.done.cancel("wake delivered");
    }
}

impl Local {
    pub(super) fn request(&mut self, now: &Moment, limit: Option<u32>) -> bool {
        if !self.wakes.request(self.wakes.requested() + 1.0, self.wake.is_some()) {
            return false;
        }
        let deadline = limit.map(|n| Duration::from_secs_f64((now.elapsed_ms + f64::from(n)) / 1000.0));
        let task = WakeTask {
            stop: Cancel::new(),
            deadline,
        };
        self.wake = Some(Lease {
            task,
            done: Cancel::new(),
        });
        true
    }

    pub(super) fn begin(&mut self, wake: bool) -> Option<super::Activity> {
        let (observer, stop, deadline) = if wake {
            let task = &self.wake.as_ref()?.task;
            self.through = Some(self.wakes.requested());
            (TeamObserver::Agent, task.stop.clone(), task.deadline)
        } else {
            (TeamObserver::Caller, Cancel::new(), None)
        };
        self.running = true;
        Some(super::Activity {
            member: self.name.clone(),
            observer,
            stop,
            deadline,
        })
    }

    pub(super) fn stopped(&self) -> bool {
        self.wake
            .as_ref()
            .is_some_and(|lease| lease.task.stop.reason().is_some())
    }

    pub(super) fn consume(&mut self, wake: Option<f64>, unanswered: bool) -> bool {
        if let Some(through) = wake {
            self.wakes.consume(through);
        }
        let covered = self.wakes.pending() && !unanswered;
        if covered {
            self.wakes.consume(self.wakes.requested());
        }
        wake.is_some() || covered
    }
}

impl Connected {
    /// Return the team-owned operation even while a direct turn holds the session.
    pub fn scheduled(&self, slot: u32) -> Result<WakeTask, Error> {
        self.local(slot)?
            .wake
            .as_ref()
            .map(|w| w.task.clone())
            .ok_or_else(|| Error::host("missing wake task"))
    }

    /// Release after the terminal observer. A new request shares the same owner until the loop goes idle.
    pub fn delivered(&mut self, slot: u32) -> bool {
        let Some(member) = self.members.get_mut(&slot) else {
            return false;
        };
        if member.wakes.after_delivery().is_some() {
            return true;
        }
        member.wake = None;
        false
    }

    /// A cancelled queue clears the roster diagnostic but retains the last settlement for wait and page tools.
    pub fn interrupted(&mut self, slot: u32) {
        self.interrupt_queue(slot, true);
    }

    pub(super) fn interrupt_queue(&mut self, slot: u32, clear: bool) {
        let Some(member) = self.members.get_mut(&slot) else {
            return;
        };
        if clear {
            member.error = None;
        }
        if member.wakes.cancel_remaining(false) {
            let name = member.name.clone();
            self.publish(Some(AgentTeamEvent::MemberRunCancelled(name)));
        }
    }

    /// Cancel the current wake task only. The returned signal settles after the last observer.
    pub fn cancel(&mut self, name: &str, reason: &str) -> Result<Option<(CleanupDeadline, Cancel)>, Error> {
        let slot = self.lookup(name)?;
        let ms = self.dispose_ms;
        let member = self.member(slot)?;
        let lease = member.wake.as_ref();
        crate::team::teardown::cancel_wake(
            || {
                member.wakes.cancel_remaining(true);
                Ok(())
            },
            || {
                Ok((
                    lease,
                    lease.map(|l| (CleanupDeadline::member(name, ms), l.done.clone())),
                ))
            },
            |current| {
                if let Some(live) = current {
                    live.task.stop.cancel(reason);
                }
                Ok(())
            },
        )
    }
}
