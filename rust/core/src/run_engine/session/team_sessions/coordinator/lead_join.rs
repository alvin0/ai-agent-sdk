use super::super::{
    JsonTeamSessions,
    commands::update::present,
    progress::Stop,
    synthesis::{Facts, Step, Synthesis, WakeId},
    timeline::{WakeReason, YieldReason},
};
use super::{Coordinator, Fault, JsonSession, ManagedFault, MemberId, WireFault, content, decode, encode, member_id};
use crate::model::{ExtraFields, Message};
use serde::Deserialize;
use serde_json::json;
mod cancel;
mod host;
mod invocations;
mod open;
mod resident;
use crate::team::coordination::join::Cause;
pub(super) use invocations::Invocations;
use invocations::{Invocation, InvocationId};
use open::Advance;

// Decode directly to keep precise clock numbers out of serde tagged-enum buffering.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct End {
    kind: EndKind,
    invocation: InvocationId,
    cancel: Option<bool>,
    stamp: Option<super::Stamp>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum EndKind {
    Done,
    Closed,
    Timeout,
    Settled { timeout: bool, failed: bool, aborted: bool },
}

impl End {
    fn settlement(&self) -> Result<Option<(Option<Cause>, &super::Stamp)>, WireFault> {
        let (cause, stamp) = match (&self.kind, self.cancel, self.stamp.as_ref()) {
            (
                EndKind::Settled {
                    timeout,
                    failed,
                    aborted,
                },
                None,
                Some(stamp),
            ) => {
                let cause = if *timeout {
                    Some(Cause::Timeout)
                } else {
                    Cause::conclude(true, *failed, *aborted)
                };
                (cause, stamp)
            }
            (EndKind::Done, Some(cancel), Some(stamp)) => (cancel.then_some(Cause::Failure), stamp),
            (EndKind::Timeout, None, Some(stamp)) => (Some(Cause::Timeout), stamp),
            (EndKind::Closed, None, _) => return Ok(None),
            _ => return Err(WireFault::Run(Fault::CompletionKind)),
        };
        Ok(Some((cause, stamp)))
    }
}

#[derive(serde::Serialize)]
struct Publication<'a> {
    order: Vec<&'static str>,
    step: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    event: Option<super::super::timeline::BudgetEvent<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeline: Option<Box<serde_json::value::RawValue>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    mail: Vec<super::caller_mail::Send>,
}

impl JsonTeamSessions {
    pub fn end_lead_join(&mut self, input: &str) -> Result<String, ManagedFault> {
        let end = decode::<End>(input)?;
        let invocation = end.invocation;
        let result = end.settlement()?;
        let managed = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if managed.lead_join.displaced.remove(&invocation) {
            return managed.publish_join_end((Vec::new(), None), false);
        }
        let lead = self.0.sessions.get(&MemberId::LEAD);
        let has_input = lead.is_some_and(|lead| managed.owes_answer(lead));
        let active = managed
            .lead_join
            .active
            .as_ref()
            .filter(|active| active.id == invocation)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        match result {
            Some((None, stamp)) if active.cancelling.is_empty() => {
                let wake_lead = managed.commit_lead(stamp, has_input)?;
                managed.publish_join_end((Vec::new(), None), wake_lead)
            }
            Some((Some(cause), stamp)) if active.cancelling.is_empty() => self.0.begin_join_cancel(stamp, cause),
            None if !active.cancelling.is_empty() => self.finish_join_cancel(end.stamp.as_ref()),
            Some(_) | None => Err(WireFault::Run(Fault::CompletionOrder).into()),
        }
    }

    pub fn advance_lead_join(&mut self, input: &str) -> Result<String, ManagedFault> {
        let mut advance = decode::<Advance>(input)?;
        if let Some(member) = advance.release_delivery {
            let terminal = self.0.observations.get(&member).is_some_and(Option::is_some);
            return Ok(encode(
                &super::super::resident::TeamObserver::Worker.release_delivery(terminal),
            )?);
        }
        if advance.wake_limit {
            let remaining = self
                .0
                .managed
                .as_mut()
                .and_then(|owner| owner.wake_budget(MemberId::LEAD, Some(&advance.stamp)));
            return Ok(encode(&remaining)?);
        }
        if let Some(clock) = advance.elapsed {
            let expired = self.0.elapsed(clock, &advance.stamp)?;
            return self.publish_wait_boundary(&expired, Vec::new());
        }
        if let Some(open) = advance.open.take() {
            return self.open_join(open, advance);
        }
        let managed = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if advance
            .invocation
            .is_some_and(|id| managed.lead_join.displaced.contains(&id))
        {
            return host::follow();
        }
        let lead = self
            .0
            .sessions
            .get_mut(&MemberId::LEAD)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let mut join = host::Join { managed, lead };
        join.publish(advance)
    }
}

impl Coordinator {
    /// The members are the ones to cancel. After the cancellation, which names
    /// the removed ones, they are the ones that are ready.
    fn publish_join_end(
        &mut self,
        (members, removed): (Vec<MemberId>, Option<&[MemberId]>),
        wake_lead: bool,
    ) -> Result<String, ManagedFault> {
        #[derive(serde::Serialize)]
        struct EndStep<'a> {
            order: Vec<&'static str>,
            #[serde(skip_serializing_if = "std::ops::Not::not")]
            cancel: bool,
            members: Vec<MemberId>,
            #[serde(skip_serializing_if = "slice_empty")]
            removed: &'a [MemberId],
            #[serde(skip_serializing_if = "Option::is_none")]
            progress: Option<Box<serde_json::value::RawValue>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            timeline: Option<Box<serde_json::value::RawValue>>,
            #[serde(rename = "wakeLead", skip_serializing_if = "std::ops::Not::not")]
            wake_lead: bool,
        }
        fn slice_empty(members: &[MemberId]) -> bool {
            members.is_empty()
        }
        let closed = removed.is_some();
        let removed = removed.unwrap_or_default();
        let (progress, timeline) = (self.take_progress()?, self.take_timeline()?);
        Ok(encode(&EndStep {
            order: present([
                ("progress", progress.is_some()),
                ("timeline", timeline.is_some()),
                ("removed", !removed.is_empty()),
                ("members", closed && !members.is_empty()),
                ("wakeLead", wake_lead),
            ]),
            cancel: !closed && !members.is_empty(),
            members,
            removed,
            progress,
            timeline,
            wake_lead,
        })?)
    }

    fn join_outcome(&self) -> Step {
        self.lead_join
            .failure
            .clone()
            .map_or(Step::Finished, |message| Step::Failed { message })
    }

    fn next_lead_join(&mut self, lead: &mut JsonSession, advance: &Advance) -> Result<Step, ManagedFault> {
        let lead_running = lead.active.is_some() || lead.compaction.is_some();
        if !lead_running {
            self.deliver_to_lead(lead, Some(&advance.stamp))?;
        }
        let pending = self.working()?;
        let owes_answer = self.owes_answer(lead);
        // The scheduler of the team starts the run for a message. That needs no automatic coordination.
        let mailed = self.lead_wake_pending && owes_answer;
        let sends_report = self.sends_report();
        let active = self
            .lead_join
            .active
            .as_mut()
            .filter(|active| Some(active.id) == advance.invocation && active.cancelling.is_empty())
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if let Some(wake) = advance.wake {
            active.synthesis.acknowledge(wake).map_err(WireFault::Run)?;
        }
        // An interrupted wake leaves the preceding answer in force, including a
        // failed attempt to synthesize a reply to an earlier message.
        if advance.stopped {
            return Ok(self.join_outcome());
        }
        if self.closing && active.run {
            return Ok(Step::Closed);
        }
        // The workers of this round can still give the lead a run that succeeds.
        let ended = active.round_ended(&pending) && !lead_running && !(owes_answer && (self.automatic_lead || mailed));
        if ended {
            active.round = Some(pending.iter().copied().collect());
        }
        // Closing settles all outstanding capabilities, including the last failure.
        if self.closing || (ended && self.lead_join.failure.is_some()) {
            return Ok(self.join_outcome());
        }
        if sends_report {
            return Ok(Step::WaitForMembers { members: Vec::new() });
        }
        let step = active
            .synthesis
            .step(Facts {
                automatic: self.automatic_lead || mailed,
                lead_running,
                lead_has_input: owes_answer,
                lead_yielded: self.automatic_lead && self.lead_run.yielded,
                pending,
                revision: self.lead_received.revision(),
            })
            .map_err(WireFault::Run)?;
        if let Step::Wake {
            add_synthesis_input, ..
        } = step
        {
            self.lead_run.answered = false;
            let reason = active.wake_reason(add_synthesis_input, self.lead_received.revision());
            // The observers have heard about the message already.
            if !std::mem::take(&mut self.lead_wake_pending) {
                self.deliver_lead_wake(lead, reason, &advance.stamp)?;
            }
        }
        Ok(step)
    }
    fn deliver_lead_wake(
        &mut self,
        lead: &mut JsonSession,
        reason: WakeReason,
        stamp: &super::Stamp,
    ) -> Result<(), ManagedFault> {
        if matches!(reason, WakeReason::Synthesis) {
            let id = self.identity.allocate()?;
            lead.inject_message(Message {
                role: "user".into(),
                content: vec![content("All workers settled — synthesize now.".into())],
                extra: ExtraFields::from_iter([
                    ("source".into(), json!({ "kind": "app", "producer": "managed-team" })),
                    ("id".into(), json!(id)),
                ]),
            })?;
        }
        self.timeline.wake(reason, stamp);
        Ok(())
    }

    pub(super) fn lead_terminal(&mut self, resolved: bool, stamp: &super::Stamp) {
        if let Some(invocation) = &mut self.lead_join.active
            && !std::mem::replace(&mut invocation.returned, true)
            && invocation.run
            && resolved
        {
            self.lead_boundary(false, stamp);
        }
    }

    fn lead_boundary(&mut self, joined: bool, stamp: &super::Stamp) {
        if self.timeline.observing() {
            self.timeline.lead_boundary(joined, self.unsettled_workers(), stamp);
        } else {
            self.timeline.record();
        }
    }

    /// The workers that have work to do, and the ones that are still being set up.
    fn unsettled_workers(&self) -> (usize, usize) {
        let unsettled = self.members.open_ids().filter(|&worker| {
            matches!(
                self.members.status(worker),
                Some(super::Status::Pending | super::Status::Running)
            )
        });
        let (mut busy, mut preparing) = (0, 0);
        for worker in unsettled {
            let setup = member_id(worker).is_ok_and(|member| self.timeline.awaits_admission(member));
            *(if setup { &mut preparing } else { &mut busy }) += 1;
        }
        (busy, preparing)
    }

    pub(in crate::run_engine::session::team_sessions) fn waiting_for_workers(&self) -> bool {
        // A queued report does not count. It starts the next run of the lead after this one.
        self.automatic_lead && !self.closing && self.members.has_unsettled()
    }

    pub(in crate::run_engine::session::team_sessions) fn manage_lead_completion(
        &mut self,
        lead: &mut JsonSession,
        step: &mut crate::run_engine::Step,
    ) -> Result<(), ManagedFault> {
        use crate::run_engine::{Reason, session::history::commit_history};
        let Some(done) = &step.done else {
            return Ok(());
        };
        if !self.waiting_for_workers()
            || done.yielded == Some(true)
            || !done.ended_turn
            || matches!(done.reason, Reason::Aborted)
        {
            return Ok(());
        }
        let continues = lead
            .active
            .as_ref()
            .is_some_and(|active| active.run.can_continue(&done.reason));
        if let Some(active) = &mut lead.active {
            commit_history(&mut lead.log, active, step)?;
        }
        if !lead.has_unanswered_input()
            && let Some(done) = &mut step.done
        {
            done.yielded = Some(true);
            self.lead_run.yields = Some(if continues {
                YieldReason::Workers
            } else {
                YieldReason::Capacity
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod receipt_tests {
    use super::{End, decode};

    #[test]
    fn checks_fractional_clock_before_finishing_a_lead_lease() -> Result<(), Box<dyn std::error::Error>> {
        let end: End =
            decode(r#"{"kind":"done","invocation":7,"cancel":true,"stamp":{"at":"now","monotonicMs":1.25}}"#)?;
        let (cancel, stamp) = end.settlement()?.ok_or("missing lead settlement")?;
        assert!(matches!(cancel, Some(super::Cause::Failure)));
        assert!((stamp.monotonic_ms - 1.25).abs() < f64::EPSILON);
        let invalid: End = decode(r#"{"kind":"closed","invocation":7,"cancel":false}"#)?;
        assert!(invalid.settlement().is_err());
        Ok(())
    }
}
