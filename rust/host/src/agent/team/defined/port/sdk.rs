//! The same operations for a live SDK session. No reference cycle through the team.
use super::super::{
    super::{AgentMemberOutcome, TeamError},
    Shared,
};
use super::{
    AgentTeam, AgentTeamSession, Cancel, Driver, Error, PortFuture, SessionDefinition, TeamInput, TeamInvocation,
    TeamSessionPort, resident,
};
use std::sync::{Arc, Weak};

pub(in crate::agent::team::defined) struct SdkSession {
    pub(in crate::agent::team::defined) owner: Weak<Driver>,
    pub(in crate::agent::team::defined) shared: Weak<Shared>,
    pub(in crate::agent::team::defined) slot: u32,
    pub(in crate::agent::team::defined) definition: SessionDefinition,
    pub(in crate::agent::team::defined) conversation: String,
}

impl SdkSession {
    fn shared(&self) -> Result<Arc<Shared>, Error> {
        self.shared.upgrade().ok_or(Error::Team(TeamError::Detached))
    }

    fn session(&self) -> Result<AgentTeamSession, Error> {
        let owner = self.owner.upgrade().ok_or(Error::Team(TeamError::Detached))?;
        Ok(AgentTeamSession {
            team: AgentTeam(owner),
            slot: self.slot,
        })
    }

    fn port(&self) -> Result<super::super::run::Port, Error> {
        self.shared()?
            .state()
            .ports
            .get(&self.slot)
            .cloned()
            .ok_or(Error::Team(TeamError::Detached))
    }

    async fn direct(&self, call: TeamInvocation) -> Result<AgentMemberOutcome, Error> {
        let mut stream = self
            .session()?
            .stream(crate::UserInput::Pending)
            .with_cancel(call.signal().clone())?;
        while let Some(event) = stream.next().await {
            call.emit(event?).await?;
        }
        let reply = stream.finish().await;
        reply.as_ref().map_err(Clone::clone)?;
        Ok(AgentMemberOutcome::from_response(&reply))
    }
}

impl TeamSessionPort for SdkSession {
    fn definition(&self) -> &SessionDefinition {
        &self.definition
    }
    fn conversation_id(&self) -> &str {
        &self.conversation
    }

    fn is_running(&self) -> Result<bool, Error> {
        self.shared()?.state().core.is_running(self.slot)
    }

    fn inject(&self, input: TeamInput) -> PortFuture<'_, u32> {
        Box::pin(async move {
            match input {
                TeamInput::User(message) => self.session()?.query(Some(message)).await.map(|r| r.count),
                TeamInput::Mail(message) => {
                    let shared = self.shared()?;
                    let count = shared.state().core.enqueue(self.slot, message)?;
                    shared.changed.send_replace(());
                    Ok(count)
                }
            }
        })
    }

    fn when_idle(&self, signal: Cancel) -> PortFuture<'_, ()> {
        Box::pin(async move {
            let port = self.port()?;
            drop(resident::Quiet::observe(&signal, port.lock()).await?);
            Ok(())
        })
    }

    fn has_unanswered_input(&self) -> PortFuture<'_, bool> {
        Box::pin(async move {
            let shared = self.shared()?;
            if shared.state().core.has_mail(self.slot)? {
                return Ok(true);
            }
            if shared.control.is_some() {
                return self.session()?.query(None).await.map(|r| r.unanswered);
            }
            let port = self.port()?;
            let session = port.lock().await;
            shared.state().core.unanswered(self.slot, &session.state)
        })
    }

    fn last_outcome(&self) -> Result<Option<AgentMemberOutcome>, Error> {
        self.shared()?.state().core.last_answer(self.slot)
    }

    fn run_pending(&self, call: TeamInvocation) -> PortFuture<'_, AgentMemberOutcome> {
        Box::pin(async move {
            let mut call = call;
            if let Some(scheduled) = call.scheduled.take().filter(|s| s.owner.ptr_eq(&self.shared)) {
                return scheduled.execute(self.shared()?, self.slot, self.port()?).await;
            }
            self.direct(call).await
        })
    }
}
