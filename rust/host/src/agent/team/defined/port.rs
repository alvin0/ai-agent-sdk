//! Custom teams attach a weak session handle. Session and run ownership stay with the application.
use super::{AgentTeam, AgentTeamSession, DefinedAgentTeamMember, Driver, Error, Response, TeamRole, resident};
use crate::{Cancel, Tool, UserMessage};
use std::sync::Arc;

mod attach;
mod contract;
mod schedule;
mod sdk;
pub use attach::TeamAttachment;
pub use contract::{PortFuture, TeamInput, TeamInvocation, TeamSessionPort};
pub(super) use sdk::SdkSession;
mod inbox;
pub(super) use inbox::Controller;

impl AgentTeam {
    /// Forward a full invocation's cancellation signal to the control plane. No application observer by default.
    pub fn observe_invocation(&self, member: &str, signal: Cancel) {
        self.0.shared.observe_invocation(member, signal);
    }
}

impl AgentTeamSession {
    /// The control plane retaining this session.
    pub fn team(&self) -> &AgentTeam {
        &self.team
    }
}

/// Explicit member metadata at attachment time.
#[derive(Clone)]
#[non_exhaustive]
pub struct TeamMemberAttachmentOptions {
    /// Requested address. The session's agent id is used by default.
    pub name: Option<String>,
    /// Public roster description. Absent by default.
    pub description: Option<String>,
    /// Extra collaboration instructions. Absent by default.
    pub instructions: Option<String>,
    /// Explicit role, if requested.
    pub role: Option<TeamRole>,
    /// Local access. Defaults to full.
    pub tools: resident::WorkerTeamTools,
}

/// The team callbacks used by a session. Called without holding the team registry lock.
pub trait TeamPort: Send + Sync {
    /// Receive a live session handle once. An error rejects the attachment.
    fn attach(&self, session: Arc<dyn TeamSessionPort>, options: TeamMemberAttachmentOptions) -> Result<(), Error>;
    /// Return tools for this sender. Called once before attachment unless tools are disabled.
    fn tools_for(&self, sender: &str, access: resident::WorkerTeamTools) -> Result<Vec<Arc<dyn Tool>>, Error>;
    /// Supply the member's contribution to the system prompt. Empty by default.
    fn instructions_for(&self, _name: &str) -> Result<String, Error> {
        Ok(String::new())
    }
    /// Observe the entire invocation. The default is silent. Observer errors do not fail a turn.
    fn observe_invocation(&self, _sender: &str, _signal: Cancel) -> Result<(), Error> {
        Ok(())
    }
    /// Project the ordered catalog before a turn. By default all tools remain visible.
    /// The model and dispatch see exactly the same projection until the turn ends.
    fn filter_catalog(&self, _sender: &str, _tools: &mut Vec<Arc<dyn Tool>>) -> Result<(), Error> {
        Ok(())
    }
}

/// Identity of an attached session. This does not retain the agent or its handlers.
#[derive(Clone)]
#[non_exhaustive]
pub struct SessionDefinition {
    /// Stable identifier from the agent definition.
    pub id: String,
}

impl DefinedAgentTeamMember {
    /// Attach to an application-owned control plane. Keep the returned handle while the session is in use.
    pub async fn attach_to(mut self, team: Arc<dyn TeamPort>) -> Result<AgentTeamSession, Error> {
        let options = TeamMemberAttachmentOptions {
            name: self.member.name.clone(),
            role: self.member.role,
            instructions: self.profile.instructions.clone(),
            description: self.profile.description.clone(),
            tools: self.profile.access(),
        };
        let name = self.member.address().to_owned();
        let tools = if matches!(options.tools, resident::WorkerTeamTools::Disabled) {
            Vec::new()
        } else {
            team.tools_for(&name, options.tools)?
        };
        let agent = &mut self.member.session.agent;
        let mut definition_builder = agent.to_builder();
        definition_builder.tools.extend(tools);
        *agent = definition_builder.build()?;
        self.profile.external();
        let mut builder = AgentTeam::builder(name.clone());
        builder.config.control = Some(Controller::new(team.clone(), &name));
        let session = builder.open()?.attach(self).await?;
        team.attach(session.team.0.shared.member(session.slot)?, options)?;
        Ok(session)
    }
}

pub(super) struct InvocationSignal {
    pub(super) signal: Cancel,
    finished: bool,
}

impl InvocationSignal {
    pub(super) fn new(reason: Option<&str>) -> Self {
        let signal = Cancel::new();
        if let Some(reason) = reason {
            signal.cancel(reason);
        }
        Self {
            signal,
            finished: false,
        }
    }
    pub(super) fn complete(mut self, result: &Result<Response, Error>) {
        self.finished = true;
        if let Err(Error::Cancelled { reason }) = result {
            self.signal.cancel(reason.clone());
        }
    }
}

impl Drop for InvocationSignal {
    fn drop(&mut self) {
        if !self.finished {
            self.signal.cancel("run dropped");
        }
    }
}
