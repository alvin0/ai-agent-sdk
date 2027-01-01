mod batch_input;
mod batch_refusals;
mod batch_tool;
mod commands;
mod controls;
pub(in crate::run_engine) use controls::validate_control;
mod coordinator;
mod defined;
mod disposal;

/// Cancellation reason for work interrupted by team disposal.
pub(super) const DISPOSED: &str = "managed agent team disposed";
mod failure;
mod local_loop;
mod mailbox;
mod ports;
pub(super) use ports::SummaryOwner;
mod progress;
pub mod resident;
mod roles;
pub(super) use roles::admit_team;
mod synthesis;
pub(super) mod timeline;
mod wait_input;
mod wait_model_inputs;
mod wait_receipts;
mod wait_tools;
mod waits;
mod wake;
mod worker_setup;
use super::{JsonSession, SessionConfig, managed_members::Generation};
use crate::run_engine::{
    Fault, RunEvents,
    wire::{WireFault, decode},
};
pub use coordinator::ManagedFault;
pub use ports::{ControlTicket, MemberSession, SharedTeam};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
struct MemberId(u32);

impl MemberId {
    const LEAD: Self = Self(0);

    fn from_js(value: f64) -> Result<Self, WireFault> {
        if !(0.0..=f64::from(u32::MAX)).contains(&value) || value.fract() != 0.0 {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "Checked integer in the u32 range"
        )]
        let index = value as u32;
        Ok(Self(index))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Admission {
    member: MemberId,
    config: SessionConfig,
}

#[derive(Default)]
struct TeamRun {
    // Occupancy covers the host promise as well as the Rust run: there are
    // windows before submission and after publication where only one is live.
    driving: std::collections::BTreeSet<MemberId>,
    // Explicit address transfers alone survive shutdown. Indexed by session, never by name.
    transferred: std::collections::BTreeSet<MemberId>,
    // A detached lead is often the only occupied slot in a map node.
    sessions: BTreeMap<MemberId, Box<JsonSession>>,
    streams: BTreeMap<MemberId, RunEvents>,
    // A delegated run can finish before the host drains its ordered observer.
    observations: BTreeMap<MemberId, Option<super::managed_members::WorkerTerminal>>,
    managed: Option<coordinator::Coordinator>,
    detached_lead: Option<(String, timeline::Timeline)>,
    /// Lifecycles of earlier leads that wait for their last hook.
    farewells: Vec<super::lifecycle::Host>,
    // Removal can precede the SessionEnd callback and its asynchronous receipt.
    retired: BTreeMap<MemberId, Box<super::lifecycle::Host>>,
    admissions: Vec<coordinator::HostAdmission>,
    newly_ready: Vec<MemberId>,
    activations: Vec<coordinator::followups::Activation>,
    redirects: Vec<coordinator::redirects::Cancellation>,
    removed: Vec<MemberId>,
    wake_lead: bool,
    waits: waits::Waits,
    wait_claims: BTreeMap<(MemberId, MemberId), Generation>,
    pending_wakes: VecDeque<(MemberId, waits::Request, super::Stamp)>,
    settlement_order: BTreeMap<MemberId, usize>,
    next_settlement: usize,
    latest_report: BTreeMap<MemberId, wait_receipts::Frame>,
    direct_controls: BTreeMap<crate::run_engine::EffectId, (MemberId, waits::Request)>,
    next_control: u32,
    pending_close: BTreeMap<coordinator::closing::CancellationId, coordinator::closing::ClosingWorker>,
    next_cancellation: u32,
    setups: worker_setup::Setups,
    preparing: worker_setup::continuations::Preparing,
    prepare_setups: Vec<MemberId>,
    setup_cancels: Vec<MemberId>,
    setup_wakes: VecDeque<(
        MemberId,
        crate::run_engine::EffectId,
        worker_setup::continuations::Released,
        super::Stamp,
    )>,
    direct_setup_wakes: BTreeMap<(MemberId, crate::run_engine::EffectId), worker_setup::continuations::Released>,
    held_calls: BTreeMap<crate::run_engine::EffectId, coordinator::public_tools::HeldCall>,
}

#[derive(Default)]
pub struct JsonTeamSessions(TeamRun);

fn append_rejection(packet: &mut String, events: &str) -> Result<(), WireFault> {
    let rows: Vec<&serde_json::value::RawValue> = serde_json::from_str(events).map_err(WireFault::Output)?;
    if let Some(row) = rows.first() {
        packet.push('\n');
        packet.push_str(&crate::js_json_utf16::decode_with(row.get().to_owned(), true));
    }
    Ok(())
}

impl JsonTeamSessions {
    pub fn configure_managed(&mut self, input: &str) -> Result<String, ManagedFault> {
        self.0.configure_managed(input)
    }

    pub fn admit_worker(&mut self, input: &str) -> Result<String, ManagedFault> {
        self.0.admit_worker(input)
    }

    pub fn mailbox_view(&self) -> Result<String, ManagedFault> {
        let managed = self.0.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        Ok(managed.mailbox_view()?)
    }

    pub fn members_view_with_activity(&self, activity: Option<&str>) -> Result<String, ManagedFault> {
        self.0.members_view(activity)
    }

    pub fn members_view(&self) -> Result<String, ManagedFault> {
        self.0.members_view(None)
    }

    pub fn workers(&self) -> Result<String, ManagedFault> {
        self.0.publish_workers()
    }

    pub fn clear(&mut self) -> Result<(), WireFault> {
        if self
            .0
            .sessions
            .values()
            .any(|session| session.active.is_some() || session.compaction.is_some())
        {
            return Err(WireFault::Run(Fault::AlreadyStarted));
        }
        self.0 = TeamRun::default();
        Ok(())
    }

    pub fn finish_dispose(&mut self, input: &str) -> Result<String, ManagedFault> {
        let stamp = crate::run_engine::wire::decode(input)?;
        self.0.finish_dispose(&stamp)?;
        let members = self.0.members_view(None)?;
        let workers = self.0.transferred_view()?;
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let closed = owner.take_timeline()?.map_or_else(
            || "null".to_owned(),
            |rows| crate::js_json_utf16::decode_with(rows.get().to_owned(), true),
        );
        // Compact JSON contains no literal newlines. Keep the final views
        // encoded until a caller actually reads them.
        let mut packet = owner.final_progress(&stamp)?;
        let timeline = owner.timeline_snapshot(&stamp)?;
        let retained = owner.timeline.forget_members();
        let ended = owner.timeline_snapshot(&stamp)?;
        for view in [timeline, members, owner.mailbox_view()?, closed, ended, workers] {
            packet.push('\n');
            packet.push_str(&view);
        }
        // Only the public rejection template survives a completed disposal.
        // No worker session or WASM handle is needed for a later spawn attempt.
        if owner.timeline.observing() {
            let (_, limit) = owner.observation_capacity();
            owner.timeline.reject_attempt(
                (
                    String::new(),
                    super::managed_request::Context::Fresh,
                    timeline::SpawnRejection::Aborted,
                ),
                (0, 0, limit),
                &stamp,
            );
            if let Some(events) = owner.take_timeline()? {
                append_rejection(&mut packet, events.get())?;
            }
        }
        packet.push('\n');
        let previous = std::mem::take(&mut self.0);
        let lead = previous
            .sessions
            .into_iter()
            .find(|(member, session)| *member == MemberId::LEAD && session.lifecycle.is_none());
        let lease = if let Some((id, session)) = lead {
            self.0.sessions.insert(id, session);
            self.0.detached_lead = previous.managed.map(|owner| owner.lead_timeline(retained));
            crate::team::drive::Lease::detached()
        } else {
            crate::team::drive::Lease::released()
        };
        packet.push_str(&crate::run_engine::wire::encode(&lease)?);
        Ok(packet)
    }

    pub fn begin_close_worker(&mut self, input: f64) -> Result<String, ManagedFault> {
        let previous = self.0.begin_close_worker(MemberId::from_js(input)?)?;
        Ok(crate::run_engine::wire::encode(&previous)?)
    }

    pub fn close_worker(&mut self, input: f64, stamp: &str) -> Result<String, ManagedFault> {
        self.publish_worker_close(MemberId::from_js(input)?, stamp)
    }

    pub fn read_result(&mut self, member: f64, for_lead: bool) -> Result<String, ManagedFault> {
        self.0.read_result(MemberId::from_js(member)?, for_lead)
    }

    pub fn admit(&mut self, input: &str) -> Result<(), WireFault> {
        if self.0.managed.is_some() {
            return Err(WireFault::Run(Fault::AlreadyStarted));
        }
        let admissions: Vec<Admission> = decode(input)?;
        let mut additions = BTreeMap::new();
        for Admission { member, config } in admissions {
            if self.0.sessions.contains_key(&member) || additions.contains_key(&member) {
                return Err(WireFault::Run(Fault::CompletionOrder));
            }
            additions.insert(member, Box::new(JsonSession::from_config(config)?));
        }
        self.0.sessions.append(&mut additions);
        Ok(())
    }

    pub fn acquire_drive(&mut self, input: f64, events: Option<&RunEvents>) -> Result<bool, WireFault> {
        let member = MemberId::from_js(input)?;
        if self.0.driving.contains(&member) {
            return Ok(false);
        }
        if let Some(events) = events {
            self.bind_stream(input, events)?;
        }
        self.0.driving.insert(member);
        Ok(true)
    }

    pub fn release_drive(&mut self, input: f64) -> Result<(), WireFault> {
        let member = MemberId::from_js(input)?;
        // A rejected preflight can release a stream before Start consumes it.
        if !self.0.streams.is_empty() {
            self.0.streams.remove(&member);
        }
        self.0.driving.remove(&member);
        Ok(())
    }

    pub fn drive_busy(&self, input: Option<f64>) -> Result<bool, WireFault> {
        Ok(match input {
            Some(id) => self.0.driving.contains(&MemberId::from_js(id)?),
            None => !self.0.driving.is_empty(),
        })
    }

    pub fn bind_stream(&mut self, input: f64, queue: &RunEvents) -> Result<(), WireFault> {
        let member = MemberId::from_js(input)?;
        let session = self.session(member)?;
        if session.active.is_some() || session.compaction.is_some() || self.0.streams.contains_key(&member) {
            return Err(WireFault::Run(Fault::AlreadyStarted));
        }
        self.0.streams.insert(member, queue.clone());
        Ok(())
    }

    pub fn checkpoint(&self, input: f64) -> Result<String, WireFault> {
        self.session(MemberId::from_js(input)?)?.checkpoint()
    }

    pub fn has_unanswered_input(&self, input: f64) -> Result<bool, WireFault> {
        Ok(self.session(MemberId::from_js(input)?)?.has_unanswered_input())
    }

    pub fn inject(&mut self, member: f64, input: &str) -> Result<u32, WireFault> {
        self.session_mut(MemberId::from_js(member)?)?.inject(input)
    }

    pub fn snapshot(&self, input: f64) -> Result<String, WireFault> {
        self.session(MemberId::from_js(input)?)?.snapshot()
    }

    pub fn remove(&mut self, input: f64) -> Result<(), ManagedFault> {
        self.remove_member(MemberId::from_js(input)?)
    }

    fn remove_member(&mut self, member: MemberId) -> Result<(), ManagedFault> {
        let session = self.session(member)?;
        if session.active.is_some() || session.compaction.is_some() {
            return Err(WireFault::Run(Fault::AlreadyStarted).into());
        }
        if self.0.managed.is_some() {
            self.0.detach_worker(member)?;
        }
        self.0.retire_session(member);
        self.0.streams.remove(&member);
        self.0
            .wait_claims
            .retain(|(sender, target), _| *sender != member && *target != member);
        self.0.settlement_order.remove(&member);
        Ok(())
    }

    fn session_mut(&mut self, id: MemberId) -> Result<&mut JsonSession, WireFault> {
        self.0
            .sessions
            .get_mut(&id)
            .map(Box::as_mut)
            .ok_or(WireFault::Run(Fault::CompletionOrder))
    }

    fn session(&self, id: MemberId) -> Result<&JsonSession, WireFault> {
        self.0
            .sessions
            .get(&id)
            .map(Box::as_ref)
            .ok_or(WireFault::Run(Fault::CompletionOrder))
    }
}

#[cfg(test)]
mod tests;

impl JsonSession {
    fn observe_team(&mut self) {
        self.observe_team = true;
    }
}
