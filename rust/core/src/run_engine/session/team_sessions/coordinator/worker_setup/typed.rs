//! Native hosts keep the provisioned member and its capabilities. Wire reports are built only for bindings.
use super::super::super::{
    resident::WorkerRequest,
    worker_setup::{Configured, SessionSource, SetupId},
};
use super::{JsonTeamSessions, ManagedFault, MemberId, Outcome, ResultStep, Stamp, Started, WireFault};
use crate::run_engine::{
    Fault,
    agent::{Definition, Error},
};

impl JsonTeamSessions {
    pub(in crate::run_engine::session::team_sessions) fn reserve_factory(
        &mut self,
        member: MemberId,
        stamp: Stamp,
    ) -> Result<(SetupId, WorkerRequest, Option<u32>), ManagedFault> {
        let setup = self.reserve_worker_setup(Started {
            lead: None,
            worker: None,
            source: None,
            member,
            stamp,
        })?;
        Ok((setup.id, setup.request, setup.timeout_ms))
    }

    fn received(
        &self,
        member: MemberId,
        at: &Stamp,
        definition: (Option<&Definition>, Option<String>),
    ) -> Result<Configured, Error> {
        let (agent, conversation_id) = definition;
        let Some(agent) = agent else {
            let owner = self.0.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
            let worker = super::worker_id(member)?;
            let request = owner.members.resolved_request(worker).map_err(ManagedFault::from)?;
            return Ok(Configured {
                agent_id: request.name,
                session: SessionSource::Template,
                conversation_id,
                inheritance: owner.worker_uses_lead_tools.then(Default::default),
            });
        };
        Ok(Configured {
            agent_id: agent.id.clone(),
            session: SessionSource::Supplied(Box::new(agent.configuration(at.at.clone())?)),
            conversation_id,
            inheritance: None,
        })
    }

    pub(in crate::run_engine::session::team_sessions) fn receive_factory(
        &mut self,
        (member, id): (MemberId, SetupId),
        stamp: &Stamp,
        response: Outcome<(Option<&Definition>, Option<String>)>,
    ) -> Result<(Result<(), Error>, Vec<MemberId>), ManagedFault> {
        let outcome = match response {
            Outcome::Ready(pair) => match self.received(member, stamp, pair) {
                Ok(config) => Outcome::Ready(config),
                Err(error) => Outcome::Failed(error.to_string()),
            },
            Outcome::Failed(reason) => Outcome::Failed(reason),
            Outcome::Cancelled => Outcome::Cancelled,
            Outcome::Stale => Outcome::Stale,
            Outcome::Expired => Outcome::Expired,
        };
        let setup = self
            .0
            .setups
            .settle((member, id), stamp.monotonic_ms, outcome)
            .map_err(WireFault::Run)?;
        let (step, ready) = self.apply_setup(member, setup, stamp)?;
        self.complete_setup(member, step.attempt(&self.0), stamp)?;
        let result = match step {
            ResultStep::Ready(_) => {
                // The typed driver assigns a run id only when it starts this member.
                Ok(())
            }
            ResultStep::Failed { message, .. } => Err(Error::host(message)),
            ResultStep::Cancelled | ResultStep::Stale => Err(Error::Team(crate::run_engine::agent::TeamError::Closed)),
        };
        Ok((result, ready))
    }
}
