//! Independently configured agent sessions connected to one local mailbox.
mod start;
pub use start::PendingStart;
mod commands;
mod inject;
mod port;
pub use port::{
    PortFuture, SessionDefinition, TeamAttachment, TeamInput, TeamInvocation, TeamMemberAttachmentOptions, TeamPort,
    TeamSessionPort,
};
mod dispatch;
mod observe;
mod run;
mod stream;
use super::{AgentMessageRecord, Error, Response, SessionBuilder, TeamRole, TeamSnapshot, resident};
use crate::{Clock, Session, UserInput};
use dispatch::LocalTool;
pub use observe::{AgentTeamBuilder, AgentTeamSubscription};
use run::Driver;
pub(super) use run::Shared;
use std::sync::Arc;
pub use stream::AgentTeamRun;

/// A local member with an independent agent, model providers and callbacks.
/// The agent id is its address unless overridden. Coordination tools are enabled by default.
pub struct DefinedAgentTeamMember {
    member: resident::DefinedMember<SessionBuilder>,
    profile: resident::Profile,
    saved: Option<crate::SessionSnapshot>,
}

impl DefinedAgentTeamMember {
    /// Add team-specific guidance to the membership prompt. None by default.
    pub fn instructions(mut self, text: impl Into<String>) -> Self {
        self.profile.instructions = Some(text.into());
        self
    }

    /// Use this session builder to open a fresh team member. Keeps the agent's instructions and tools.
    pub fn new(session: SessionBuilder) -> Self {
        let agent_id = session.agent.definition.id.clone();
        Self {
            member: resident::DefinedMember {
                name: None,
                agent_id,
                role: None,
                session,
            },
            profile: resident::Profile::default(),
            saved: None,
        }
    }

    /// Restore a conversation when attaching, including its task memory. By default a member starts fresh.
    pub fn restore(mut self, snapshot: crate::SessionSnapshot) -> Self {
        self.saved = Some(snapshot);
        self
    }

    /// Override the address. By default the member uses its agent id.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.member.name = Some(name.into());
        self
    }

    /// Select a role. An explicit lead overrides the first member's implicit role.
    pub fn role(mut self, role: TeamRole) -> Self {
        self.member.role = Some(role);
        self
    }

    /// Supply the conversation id. Defaults to the definition's id, or a fresh id.
    pub fn conversation_id(mut self, id: impl Into<String>) -> Self {
        self.profile.conversation_id = Some(id.into());
        self
    }

    /// Provide a description visible to other members. Absent by default.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.profile.description = Some(description.into());
        self
    }

    /// Set the peer type used to match lifecycle hooks. Defaults to "worker" on peers, absent on the lead.
    pub fn agent_type(mut self, kind: impl Into<String>) -> Self {
        self.profile.agent_type = Some(kind.into());
        self
    }

    /// Pass the assigned task to SubagentStart. Absent by default. Does not inject a prompt.
    pub fn lifecycle_task(mut self, task: impl Into<String>) -> Self {
        self.profile.lifecycle_task = Some(task.into());
        self
    }

    /// Append member instructions. Defaults to the team's routing guidance alone.
    pub fn collaboration_instructions(mut self, text: impl Into<String>) -> Self {
        self.profile.collaboration = Some(text.into());
        self
    }

    /// Enable team tools. Enabled by default.
    pub fn tools(mut self, enabled: bool) -> Self {
        self.profile.tools = Some(enabled);
        self
    }

    /// Restrict this member to roster lookup and quiet messages. Full coordination is the default.
    pub fn reporting(mut self) -> Self {
        self.profile.reporting = true;
        self
    }
}

/// A named local team of independently configured sessions. No worker template is required.
#[derive(Clone)]
pub struct AgentTeam(Arc<Driver>);
impl AgentTeam {
    pub(super) fn shared(&self) -> &Arc<Shared> {
        &self.0.shared
    }
    /// Create a team with an empty mailbox and no attached sessions.
    pub fn new(id: impl Into<String>) -> Result<Self, Error> {
        Self::builder(id).open()
    }

    /// Configure a group of members to attach atomically. No session is opened before `open`.
    pub fn define(&self, members: impl IntoIterator<Item = DefinedAgentTeamMember>) -> AgentTeamDefinition {
        AgentTeamDefinition {
            team: self.clone(),
            members: members.into_iter().collect(),
            id: None,
        }
    }

    /// Read the current roster in registration order.
    pub async fn member_names(&self) -> Result<Vec<String>, Error> {
        Ok(self.snapshot().await?.members.into_iter().map(|row| row.name).collect())
    }

    /// Return the current timeline and roster, including the results of team wakes.
    pub async fn snapshot(&self) -> Result<TeamSnapshot, Error> {
        self.0.shared.snapshot()
    }

    /// Return accepted messages in delivery order. Initially empty.
    pub async fn messages(&self) -> Vec<AgentMessageRecord> {
        self.0.shared.messages()
    }

    /// Cancel outstanding runs and wait for the sessions to stop. Repeated close is safe.
    pub async fn close(&self) -> Result<(), Error> {
        self.0.close().await
    }
}

/// Pending connections. Members inherit a shared conversation id only if one is configured.
pub struct AgentTeamDefinition {
    team: AgentTeam,
    members: Vec<DefinedAgentTeamMember>,
    id: Option<String>,
}

impl AgentTeamDefinition {
    /// Supply the default conversation id. By default every session generates its own.
    pub fn conversation_id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Validate the graph, then open its sessions. A failed open leaves the team's prior connections untouched.
    pub async fn open(self) -> Result<DefinedAgentTeam, Error> {
        let shared = &self.team.0.shared;
        let entries = self
            .members
            .into_iter()
            .map(|entry| {
                let resident::DefinedMember {
                    name,
                    agent_id,
                    role,
                    session,
                } = entry.member;
                resident::DefinedMember {
                    name,
                    agent_id,
                    role,
                    session: (session, entry.profile, entry.saved),
                }
            })
            .collect();
        let members = shared.open(entries, self.id, Arc::downgrade(&self.team.0))?;
        Ok(DefinedAgentTeam {
            team: self.team,
            members,
        })
    }
}

/// Connected sessions keyed by the member names supplied to the definition.
pub struct DefinedAgentTeam {
    team: AgentTeam,
    members: Vec<(String, u32)>,
}

impl DefinedAgentTeam {
    /// Return names in definition order. A renamed session has no implicit alias.
    pub fn session_names(&self) -> Vec<&str> {
        self.members.iter().map(|(name, _)| name.as_str()).collect()
    }

    /// Look up a single attached session by name.
    pub fn session(&self, name: &str) -> Result<AgentTeamSession, Error> {
        let slot = resident::Connected::session(&self.members, name)?;
        Ok(AgentTeamSession {
            team: self.team.clone(),
            slot,
        })
    }

    /// Run a member by address, retaining its history and tools for later turns.
    pub async fn run(&self, name: &str, input: impl Into<UserInput>) -> Result<Response, Error> {
        self.session(name)?.run(input).await
    }
}

/// A handle to an attached session. Runs on this handle share one conversation.
#[derive(Clone)]
pub struct AgentTeamSession {
    team: AgentTeam,
    slot: u32,
}

impl AgentTeamSession {
    /// Send one turn to this member and return its full response.
    pub async fn run(&self, input: impl Into<UserInput>) -> Result<Response, Error> {
        self.team
            .0
            .shared
            .turn(self.slot, Some(stream::Start::new(input.into())))
            .await
    }
}
