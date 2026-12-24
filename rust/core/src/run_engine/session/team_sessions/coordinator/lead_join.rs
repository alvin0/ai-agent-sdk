use super::super::{
    JsonTeamSessions,
    commands::update::present,
    progress::Stop,
    synthesis::{Facts, Step, Synthesis, WakeId},
    timeline::WakeReason,
};
use super::{Coordinator, Fault, JsonSession, ManagedFault, MemberId, WireFault, content, decode, encode, member_id};
use crate::model::{ExtraFields, Message};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeSet;
mod cancel;
mod host;
mod open;
use open::Open;

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, serde::Serialize)]
#[serde(transparent)]
struct InvocationId(u32);

#[derive(Default)]
pub(super) struct Invocations {
    next: u32,
    active: Option<Invocation>,
}

struct Invocation {
    id: InvocationId,
    synthesis: Synthesis,
    admitted: BTreeSet<MemberId>,
    cancelling: Vec<MemberId>,
    observed_notice_revision: u64,
    interim: bool,
    manual: bool,
    returned: bool,
    timed_out: bool,
    failure: Option<String>,
}

impl Invocations {
    pub(super) fn active(&self) -> bool {
        self.active.is_some()
    }

    pub(super) fn record_outcome(&mut self, outcome: &super::WorkerTerminal) {
        if let Some(invocation) = &mut self.active {
            invocation.failure = match &outcome.reason {
                crate::run_engine::Reason::Error { failure } => Some(failure.message.clone()),
                _ => None,
            };
        }
    }

    pub(super) fn record(&mut self, member: MemberId) {
        if let Some(active) = &mut self.active {
            active.admitted.insert(member);
        }
    }
}

// Decode directly to keep precise clock numbers out of serde tagged-enum buffering.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct End {
    kind: EndKind,
    invocation: InvocationId,
    cancel: Option<bool>,
    synthesis: Option<String>,
    stamp: Option<super::Stamp>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum EndKind {
    Done,
    Closed,
    Timeout,
    Settled { timeout: bool, failed: bool },
}

impl End {
    fn settlement(&self) -> Result<Option<(bool, &super::Stamp)>, WireFault> {
        match (&self.kind, self.cancel, self.stamp.as_ref()) {
            (EndKind::Settled { timeout, failed }, None, Some(stamp)) => Ok(Some((*timeout || *failed, stamp))),
            (EndKind::Done, Some(cancel), Some(stamp)) => Ok(Some((cancel, stamp))),
            (EndKind::Timeout, None, Some(stamp)) => Ok(Some((true, stamp))),
            (EndKind::Closed, None, None) => Ok(None),
            _ => Err(WireFault::Run(Fault::CompletionKind)),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Advance {
    open: Option<Open>,
    #[serde(default)]
    running: bool,
    invocation: Option<InvocationId>,
    wake: Option<WakeId>,
    stamp: super::Stamp,
}

#[derive(serde::Serialize)]
struct Publication<'a> {
    order: Vec<&'static str>,
    step: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    event: Option<super::super::timeline::BudgetEvent<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeline: Option<Box<serde_json::value::RawValue>>,
}

impl JsonTeamSessions {
    pub fn end_lead_join(&mut self, input: &str) -> Result<String, ManagedFault> {
        let end = decode::<End>(input)?;
        let invocation = end.invocation;
        let result = end.settlement()?;
        let error = end
            .synthesis
            .as_ref()
            .map(|message| format!("Lead synthesis failed: {message}"));
        let timeout = matches!(end.kind, EndKind::Timeout | EndKind::Settled { timeout: true, .. });
        let has_input = self
            .0
            .sessions
            .get(&MemberId::LEAD)
            .is_some_and(JsonSession::has_unanswered_input);
        let managed = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let active = managed
            .lead_join
            .active
            .as_ref()
            .filter(|active| active.id == invocation)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        match result {
            Some((false, stamp)) if active.cancelling.is_empty() => {
                if active.returned && managed.automatic_lead && managed.timeline.observing() {
                    managed.timeline.lead_boundary(true, managed.busy_worker_count(), stamp);
                }
                managed.lead_join.active = None;
                managed.finish_progress(stamp, Stop::RunEnded);
                let wake_lead = std::mem::take(&mut managed.lead_wake_pending) && has_input;
                managed.publish_join_end((Vec::new(), None), wake_lead, error)
            }
            Some((true, stamp)) if active.cancelling.is_empty() => {
                managed.begin_join_cancel(&mut self.0.setups, stamp, (timeout, error))
            }
            None if !active.cancelling.is_empty() => self.finish_join_cancel(),
            Some(_) | None => Err(WireFault::Run(Fault::CompletionOrder).into()),
        }
    }

    pub fn advance_lead_join(&mut self, input: &str) -> Result<String, ManagedFault> {
        let advance = decode::<Advance>(input)?;
        if let Some(open) = advance.open {
            return self.open_join(open, advance.running);
        }
        let managed = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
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
        error: Option<String>,
    ) -> Result<String, ManagedFault> {
        #[derive(serde::Serialize)]
        struct EndStep<'a> {
            order: Vec<&'static str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            error: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            cancel: Option<&'static str>,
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
            cancel: (!members.is_empty()).then_some(if error.is_some() { "wrapped" } else { "original" }),
            error,
            members,
            removed,
            progress,
            timeline,
            wake_lead,
        })?)
    }

    fn next_lead_join(&mut self, lead: &mut JsonSession, advance: &Advance) -> Result<Step, ManagedFault> {
        let lead_running = lead.active.is_some() || lead.compaction.is_some();
        if !lead_running {
            self.deliver_to_lead(lead, Some(&advance.stamp))?;
        }
        let pending = self
            .members
            .open_ids()
            .map(member_id)
            .filter(|member| member.as_ref().map(|n| self.pending(*n)).unwrap_or(true))
            .collect::<Result<Vec<_>, _>>()?;
        let active = self
            .lead_join
            .active
            .as_mut()
            .filter(|active| Some(active.id) == advance.invocation && active.cancelling.is_empty())
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if let Some(wake) = advance.wake {
            active.synthesis.acknowledge(wake).map_err(WireFault::Run)?;
        }
        if let Some(message) = active.failure.take() {
            return Ok(Step::Failed { message });
        }
        // Closing settles the host capabilities without running more worker
        // turns. Waiting on those same resolved promises would spin forever.
        if self.closing {
            return Ok(Step::Finished);
        }
        let step = active
            .synthesis
            .step(Facts {
                automatic: self.automatic_lead,
                lead_running,
                // A host-only spawn leaves its report for the next explicit lead request.
                lead_has_input: (active.returned || !self.lead_driven.is_empty()) && lead.has_unanswered_input(),
                lead_yielded: self.automatic_lead
                    && self.last_lead_outcome.as_ref().is_some_and(|outcome| outcome.yielded),
                pending,
                revision: self.lead_received.revision(),
            })
            .map_err(WireFault::Run)?;
        if let Step::Wake {
            add_synthesis_input, ..
        } = step
        {
            let revision = self.lead_received.revision();
            let reason = if add_synthesis_input {
                WakeReason::Synthesis
            } else if revision != active.observed_notice_revision {
                WakeReason::Settlement
            } else {
                WakeReason::Host
            };
            active.observed_notice_revision = revision;
            self.deliver_lead_wake(lead, reason, &advance.stamp)?;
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

    pub(super) fn lead_terminal(&mut self, yielded: bool, stamp: &super::Stamp) {
        if !self.timeline.observing() {
            if let Some(invocation) = &mut self.lead_join.active {
                invocation.returned = true;
            }
            return;
        }
        let busy = self.busy_worker_count();
        if yielded {
            self.timeline.lead_yielded(busy != 0, stamp);
        }
        if let Some(invocation) = &mut self.lead_join.active
            && !std::mem::replace(&mut invocation.returned, true)
        {
            self.timeline.lead_boundary(false, busy, stamp);
        }
    }

    fn busy_worker_count(&self) -> usize {
        self.members
            .open_ids()
            .filter(|&worker| {
                matches!(
                    self.members.status(worker),
                    Some(super::Status::Pending | super::Status::Running)
                )
            })
            .count()
    }

    pub(in crate::run_engine::session::team_sessions) fn waiting_for_workers(&self) -> bool {
        // Settled reports remain queued until the active lead releases
        // its transcript. A deep self-check here would see the stale input.
        self.automatic_lead && !self.closing && (self.members.has_unsettled() || self.notices.pending())
    }

    pub(in crate::run_engine::session::team_sessions) fn manage_lead_completion(
        &self,
        lead: &mut JsonSession,
        step: &mut crate::run_engine::Step,
    ) -> Result<(), ManagedFault> {
        use crate::run_engine::{Reason, session::history::commit_history};
        let Some(done) = &step.done else {
            return Ok(());
        };
        if !self.waiting_for_workers()
            || done.yielded == Some(true)
            || !matches!(done.reason, Reason::Completed | Reason::BudgetExhausted { .. })
        {
            return Ok(());
        }
        if let Some(active) = &mut lead.active {
            commit_history(&mut lead.log, active, step)?;
        }
        if !lead.has_unanswered_input()
            && let Some(done) = &mut step.done
        {
            done.yielded = Some(true);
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
        assert!(cancel);
        assert!((stamp.monotonic_ms - 1.25).abs() < f64::EPSILON);
        let invalid: End = decode(r#"{"kind":"closed","invocation":7,"cancel":false}"#)?;
        assert!(invalid.settlement().is_err());
        Ok(())
    }
}
