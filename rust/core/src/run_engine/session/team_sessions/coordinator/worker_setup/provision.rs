//! Build the session of a worker from what its factory has returned.
use super::super::super::{JsonTeamSessions, worker_setup::Configured};
use super::super::{Fault, JsonSession, ManagedFault, MemberId, RosterFault, WireFault, start_mail, worker_id};
use super::{Ready, ResultStep};
use crate::model::Message;
use crate::run_engine::session::{Stamp, managed_request::Context};
use serde_json::value::to_raw_value;
use std::{collections::BTreeMap, sync::Arc};

/// Why no worker starts. A refusal ends only this worker.
enum Failure {
    Refused(String),
    Team(ManagedFault),
}

impl From<ManagedFault> for Failure {
    fn from(fault: ManagedFault) -> Self {
        Self::Team(fault)
    }
}

impl From<RosterFault> for Failure {
    fn from(fault: RosterFault) -> Self {
        Self::Team(fault.into())
    }
}

impl From<WireFault> for Failure {
    fn from(fault: WireFault) -> Self {
        Self::Team(fault.into())
    }
}

fn refused(error: impl std::fmt::Display) -> Failure {
    Failure::Refused(error.to_string())
}

impl JsonTeamSessions {
    pub(super) fn provision_worker(
        &mut self,
        member: MemberId,
        configured: Configured,
        at: &Stamp,
    ) -> Result<(ResultStep, Vec<MemberId>), ManagedFault> {
        match self.provision(member, configured, at) {
            Ok(ready) => Ok((ResultStep::Ready(Box::new(ready)), Vec::new())),
            Err(Failure::Refused(message)) => self.reject_worker_setup(member, (message, false), at),
            Err(Failure::Team(fault)) => Err(fault),
        }
    }

    /// The session of the worker, with the controls of its role and without a conversation.
    fn draft(&mut self, member: MemberId, configured: Configured, at: &Stamp) -> Result<JsonSession, Failure> {
        let Configured {
            session,
            agent_id,
            inheritance,
            ..
        } = configured;
        if agent_id.is_empty() || agent_id.len() > 256 {
            return Err(refused("invalid worker agent identity"));
        }
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if let Some(guards) = &inheritance {
            guards.check(&owner.template).map_err(refused)?;
        }
        let mut config = session.resolve(&owner.template, at.at.clone(), inheritance.is_some());
        let role = owner.member_role(member);
        let commissioned = owner.members.has_dependencies(worker_id(member)?);
        owner.install_scoped_worker_controls(&mut config, (role.as_ref(), commissioned));
        JsonSession::from_config(config).map_err(refused)
    }

    fn provision(&mut self, member: MemberId, mut configured: Configured, at: &Stamp) -> Result<Ready, Failure> {
        let agent_id = configured.agent_id.clone();
        let conversation = configured.conversation_id.take();
        if conversation
            .as_deref()
            .is_some_and(|id| !crate::run_engine::agent::options::creation::valid_id(id))
        {
            return Err(refused(crate::agent_definition::session_options::INVALID_CONVERSATION));
        }
        let inherits = configured.inheritance.is_some();
        let mut candidate = self.draft(member, configured, at)?;
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let worker = worker_id(member)?;
        // The setup can end long after the request, for example behind a queue. The worker then
        // continues the conversation that the lead has now.
        let received = if matches!(owner.members.resolved_request(worker)?.context, Context::Fork) {
            continue_lead(&self.0.sessions, member, &mut candidate).map_err(refused)?
        } else {
            None
        };
        let sessions = &mut self.0.sessions;
        let current = sessions
            .get_mut(&member)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if current.active.is_some() || owner.closing {
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        }
        owner.check_place().map_err(refused)?;
        match received {
            Some(messages) => messages
                .into_iter()
                .try_for_each(|message| candidate.inject_message(message).map(|_| ())),
            None if candidate.log.caller.is_some() => current
                .log
                .received()
                .into_iter()
                .try_for_each(|message| candidate.inject_message(message).map(|_| ())),
            None => candidate.log.take_before_start(&mut current.log),
        }
        .map_err(refused)?;
        candidate.history = candidate.log.messages().cloned().collect();
        let role = owner.member_role(member);
        let tool_scope = owner.restrict_catalog(&mut candidate, (role.as_ref(), owner.deny_child_spawn, inherits));
        owner.install_worker_identity(&mut candidate, worker, &agent_id)?;
        candidate.observe_team();
        **current = candidate;
        owner.join_team((member, worker), (&agent_id, conversation), at)?;
        let mail = owner.stage_held(start_mail::Step::Task, member)?;
        let worker = owner.members.worker(worker).ok_or(RosterFault::UnknownWorker)?;
        Ok(Ready {
            driver: serde_json::Value::Null,
            launch: None,
            settlement: crate::team::host_ports::ready_settlement(),
            agent_id,
            use_lead_tools: inherits,
            worker: to_raw_value(worker).map_err(WireFault::Output)?,
            tool_scope,
            mail,
        })
    }
}

/// Copy the conversation of the lead into a forked worker, and return what the worker received.
fn continue_lead(
    sessions: &BTreeMap<MemberId, Box<JsonSession>>,
    member: MemberId,
    candidate: &mut JsonSession,
) -> Result<Option<Vec<Arc<Message>>>, WireFault> {
    let Some((lead, current)) = sessions.get(&MemberId::LEAD).zip(sessions.get(&member)) else {
        return Ok(None);
    };
    lead.lend_history(&mut candidate.log)?;
    Ok(Some(current.log.received()))
}
