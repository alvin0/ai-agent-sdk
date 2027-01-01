//! Reserve one lead lease, coalescing quiet callers on the current owner.
use super::{
    super::Stamp, Fault, Invocation, InvocationId, JsonTeamSessions, ManagedFault, MemberId, Synthesis, WakeId,
    WakeReason, WireFault, encode,
};
use serde_json::json;
use std::collections::BTreeSet;

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Open {
    Run,
    Quiet,
    Observe,
    Steer,
    /// The application wakes a member. Without a member this is the lead.
    Wake,
    /// A run that the team started for the lead has failed, maybe before its first request.
    Failed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Advance {
    pub(super) open: Option<Open>,
    #[serde(default)]
    pub(super) wake_limit: bool,
    #[serde(default)]
    pub(super) stopped: bool,
    pub(super) release_delivery: Option<MemberId>,
    pub(super) elapsed: Option<super::super::wake_deadlines::WakeClock>,
    #[serde(default)]
    intercept: bool,
    #[serde(default)]
    pub(super) running: bool,
    pub(super) invocation: Option<InvocationId>,
    pub(super) wake: Option<WakeId>,
    failure: Option<String>,
    reason: Option<WakeReason>,
    member: Option<MemberId>,
    pub(super) stamp: Stamp,
}

impl JsonTeamSessions {
    pub fn begin_lead_join(&mut self) -> Result<String, ManagedFault> {
        Ok(encode(&self.reserve_join((false, true))?)?)
    }

    pub(super) fn reserve_join(&mut self, (manual, run): (bool, bool)) -> Result<InvocationId, ManagedFault> {
        let managed = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if managed.closing || managed.lead_join.active.is_some() {
            return Err(WireFault::Run(Fault::AlreadyStarted).into());
        }
        let id = InvocationId(managed.lead_join.next);
        managed.lead_join.next = managed
            .lead_join
            .next
            .checked_add(1)
            .ok_or(WireFault::Run(Fault::IdExhausted))?;
        managed.lead_join.active = Some(Invocation {
            id,
            synthesis: Synthesis::default(),
            admitted: BTreeSet::new(),
            cancelling: Vec::new(),
            observed_notice_revision: managed.lead_received.revision(),
            interim: false,
            manual,
            run,
            returned: false,
            timed_out: false,
            round: None,
        });
        if run {
            managed.lead_join.failure = None;
        }
        Ok(id)
    }

    pub(super) fn open_join(&mut self, open: Open, advance: Advance) -> Result<String, ManagedFault> {
        if matches!(open, Open::Wake) {
            let reason = advance.reason.unwrap_or(WakeReason::Host);
            return self.host_wake(advance.member, reason, &advance.stamp);
        }
        let managed = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if advance.intercept {
            managed.use_host_sender();
        }
        if let Some(message) = advance.failure {
            managed.lead_run.failure.get_or_insert_with(|| message.clone());
            managed.lead_join.failure.get_or_insert(message);
            // The input of a run that could not start does not ask for the same run again.
            managed.lead_run.owed &= managed.lead_run.answered;
        }
        let active = &mut managed.lead_join.active;
        let run = matches!(open, Open::Run);
        let manual = match open {
            Open::Steer => {
                managed.steered(advance.running, &advance.stamp);
                return Ok(encode(&json!({"timeline": managed.take_timeline()?}))?);
            }
            Open::Failed => return Ok("null".into()),
            Open::Observe => {
                let retain = if let Some(join) = active {
                    join.interim = true;
                    true
                } else {
                    false
                };
                return Ok(encode(&json!({"retain":retain}))?);
            }
            Open::Quiet if active.is_some() => return Ok(encode(&json!({"kind":"join"}))?),
            Open::Run if advance.running || active.as_ref().is_some_and(|join| join.run) => {
                return Ok(encode(&json!({
                    "kind":"busy","message":"managed lead is already running"
                }))?);
            }
            Open::Run => {
                let waiting = active.take().map(|join| join.id);
                managed.lead_join.displaced.extend(waiting);
                !managed.automatic_lead
            }
            Open::Quiet | Open::Wake => false,
        };
        let invocation = self.reserve_join((manual, run))?;
        Ok(encode(
            &json!({"kind":"start","invocation":invocation,"invalid":"Unknown lead join step"}),
        )?)
    }
}

impl Advance {
    pub(super) fn resident(invocation: InvocationId, wake: Option<WakeId>, stamp: Stamp) -> Self {
        Self {
            open: None,
            elapsed: None,
            release_delivery: None,
            wake_limit: false,
            stopped: false,
            intercept: false,
            running: false,
            invocation: Some(invocation),
            wake,
            failure: None,
            reason: None,
            member: None,
            stamp,
        }
    }
}
