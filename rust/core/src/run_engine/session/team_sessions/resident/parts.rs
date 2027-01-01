//! Explicit transfers preserve ownership outside the team, unlike normal worker closure.
use super::{Error, Member, Moment, Team, TeamClose};
use crate::run_engine::{
    agent::{HookBatch, ending::Ending},
    lifecycle_hooks::session::End,
};

impl Member {
    /// Select a settled response before treating a closed worker channel as cancelled.
    /// With a live channel and no response, wait for the next publication.
    pub fn read<T>(settled: Option<T>, closed: bool) -> Result<Option<T>, Error> {
        use crate::team::host_ports::routing::WorkerRead;
        match WorkerRead::plan(settled.is_some() || closed, || Ok::<_, Error>(()), || Ok(settled))? {
            WorkerRead::Snapshot(None) => Err(Error::Cancelled {
                reason: "worker closed".into(),
            }),
            WorkerRead::Snapshot(value) => Ok(value),
            WorkerRead::Await => Ok(None),
        }
    }
}
/// Where to release a named address. The application owns a transferred local session.
pub enum ReleaseAddress {
    /// Release a link without cancelling its transport.
    Unlink(super::LinkId),
    /// Return the idle worker to its caller.
    Transfer(Member),
}

impl Team {
    /// Resolve an attached worker or link for detachment. The managed lead is owned by this team.
    pub fn release_address(&self, name: &str) -> Result<ReleaseAddress, Error> {
        use crate::team::coordination::leases::Route;
        let link = self.state.0.managed.as_ref().and_then(|owner| owner.link_named(name));
        let member = self.member(name);
        let selected = match Route::resolve(member == Some(Member::lead()), link.is_some()) {
            Route::Hosted => link.map(ReleaseAddress::Unlink),
            Route::Worker => member.map(ReleaseAddress::Transfer),
            Route::Lead => None,
        };
        selected.ok_or_else(|| Error::config(crate::team::teardown::missing(name)))
    }

    /// Detach the session without closing it. Completed worker results still belong to the roster.
    pub fn transfer(&mut self, member: Member, running: bool, now: Moment) -> Result<(), Error> {
        self.check(member)?;
        if !crate::team::Roster::can_detach(running, || Ok::<_, Error>(self.state.0.driving.contains(&member.0)))? {
            let name = self.address(member).ok_or_else(|| Error::host("missing member"))?;
            return Err(Error::host(format!("{}{name}'", crate::team::Roster::BUSY)));
        }
        Ok(self.state.0.release_member(member.0, &now.into(), true)?)
    }

    /// Detach and release an idle worker. A running worker has to be closed explicitly.
    pub fn remove_worker(
        &mut self,
        member: Member,
        running: bool,
        now: Moment,
    ) -> Result<Option<(HookBatch, Ending)>, Error> {
        use crate::team::host_ports::routing::{self, Remove};
        self.check(member)?;
        let mut ending = None;
        for step in routing::remove(running) {
            match step {
                Remove::Running => {
                    let name = self.address(member).ok_or_else(|| Error::host("missing member"))?;
                    return Err(Error::host(crate::team::teardown::running(name)));
                }
                Remove::Detach => self.state.0.release_member(member.0, &now.clone().into(), false)?,
                Remove::Forget => ending = self.end_worker(member)?,
                Remove::Unregister => {
                    self.state.remove_member(member.0)?;
                    self.entries.remove(&member.0);
                    self.configured.remove(&member.0);
                }
            }
        }
        Ok(ending)
    }

    /// Whether the old owner still has a record for this session after disposal.
    pub fn retains(&self, member: Member) -> bool {
        self.state.0.transferred.contains(&member.0)
    }

    /// Include a drain wave when a session can have an end callback, even without a factory.
    pub fn shutdown_plan(&self, factory: bool) -> TeamClose {
        TeamClose::resident(
            factory
                || self
                    .state
                    .0
                    .sessions
                    .values()
                    .any(|session| session.lifecycle.is_some()),
        )
    }

    /// SessionEnd effects in admission order after the last cancellation settles.
    pub fn ending_members(&self) -> Vec<Member> {
        let ids = self
            .entries
            .keys()
            .filter(|id| **id != super::MemberId::LEAD)
            .copied()
            .collect();
        self.state
            .0
            .session_ends(ids)
            .into_iter()
            .map(|id| self.current(id))
            .collect()
    }

    /// Take a session's last hook batch, absent for a member without lifecycle hooks.
    pub fn end_worker(&mut self, member: Member) -> Result<Option<(HookBatch, Ending)>, Error> {
        let Some(id) = self.conversation_id(member).map(str::to_owned) else {
            return Ok(None);
        };
        let Some(session) = self.state.0.sessions.get_mut(&member.0) else {
            return Ok(None);
        };
        let batch = session.shutdown(End::Close, id)?;
        Ok(batch.zip(session.lifecycle.take().map(Ending)))
    }
}
