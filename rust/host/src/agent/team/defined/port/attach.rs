//! A single roster admits both application sessions and SDK builders.
use super::{
    AgentTeam, AgentTeamSession, DefinedAgentTeamMember, Error, PortFuture, TeamMemberAttachmentOptions,
    TeamSessionPort, resident,
};
use std::sync::Arc;

/// A session accepted by [AgentTeam::attach]. The application retains its own port.
/// An SDK builder creates a new session and returns its owning handle.
pub trait TeamAttachment: Send + 'static {
    /// The created SDK session, or `()` for a port already owned by the application.
    type Attached;
    /// Open a new session or register an existing one using default attachment options.
    fn attach(self, team: &AgentTeam) -> PortFuture<'_, Self::Attached>;
}

impl TeamAttachment for DefinedAgentTeamMember {
    type Attached = AgentTeamSession;
    fn attach(self, team: &AgentTeam) -> PortFuture<'_, Self::Attached> {
        Box::pin(async move {
            let group = team.define([self]).open().await?;
            let (name, _) = group
                .members
                .first()
                .ok_or(Error::Team(super::super::super::TeamError::Detached))?;
            group.session(name)
        })
    }
}

impl<T: TeamSessionPort + 'static> TeamAttachment for Arc<T> {
    type Attached = ();
    fn attach(self, team: &AgentTeam) -> PortFuture<'_, ()> {
        let session: Arc<dyn TeamSessionPort> = self;
        session.attach(team)
    }
}

impl TeamAttachment for Arc<dyn TeamSessionPort> {
    type Attached = ();
    fn attach(self, team: &AgentTeam) -> PortFuture<'_, ()> {
        Box::pin(async move { team.attach_port(self, TeamMemberAttachmentOptions::default()) })
    }
}

impl Default for TeamMemberAttachmentOptions {
    fn default() -> Self {
        Self {
            name: None,
            description: None,
            instructions: None,
            role: None,
            tools: resident::WorkerTeamTools::Full,
        }
    }
}

impl AgentTeam {
    /// Attach an SDK builder or a shared application session. By default its id is the member address.
    pub async fn attach<A: TeamAttachment>(&self, member: A) -> Result<A::Attached, Error> {
        member.attach(self).await
    }

    /// Attach an existing session with an explicit role or address. The default lookup uses its definition id.
    pub fn attach_port(
        &self,
        session: Arc<dyn TeamSessionPort>,
        options: TeamMemberAttachmentOptions,
    ) -> Result<(), Error> {
        let id = session.definition().id.clone();
        let conversation = session.conversation_id().to_owned();
        let entry = resident::DefinedMember {
            name: options.name,
            agent_id: id.clone(),
            role: options.role,
            session: (id, conversation),
        };
        let shared = &self.0.shared;
        let mut state = shared.state();
        let slots = state.core.connect(vec![entry], shared.now(), |member| {
            let mut profile = resident::Profile::default();
            profile.description = options.description.clone();
            profile.instructions = options.instructions.clone();
            profile.set_access(options.tools);
            Ok(((), profile, member.session.0, member.session.1))
        })?;
        for (slot, ()) in slots {
            state.members.insert(slot, session.clone());
        }
        drop(state);
        shared.publish();
        Ok(())
    }
}
