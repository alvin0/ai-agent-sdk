//! Both team handles use the same send task, successor handshake and deadline.
use super::{
    super::{AgentTeam, TeamError, defined::Shared},
    AgentTeamEvent, Cancel, Driver, Error, LinkAgentOptions, LinkId, LinkedAgent, LinkedAgentMember,
    LinkedAgentTransport, LinkedReservation, LinkedSendId, LinkedWork, Links, Logger, Mutex, Outcome, PeerDescription,
    Reply, Weak, oneshot, operation,
};
use crate::runtime::Permit;
use std::sync::Arc;

#[derive(Clone)]
pub(super) enum Owner {
    Managed(Weak<Mutex<Driver>>),
    Connected(Weak<Shared>),
}

fn live<T>(weak: &Weak<T>) -> Result<Arc<T>, Error> {
    weak.upgrade().ok_or(Error::Team(TeamError::Closed))
}

impl Owner {
    pub(super) async fn view(&self, id: LinkId) -> Result<LinkedAgentMember, Error> {
        match self {
            Self::Managed(owner) => {
                let owner = live(owner)?;
                let driver = owner.lock().await;
                driver.check()?;
                driver.core.peer(id)
            }
            Self::Connected(owner) => live(owner)?.state().core.peer(id),
        }
    }

    pub(super) async fn unlink(&self, id: LinkId) -> Result<(), Error> {
        match self {
            Self::Managed(owner) => {
                let owner = live(owner)?;
                let mut driver = owner.lock().await;
                driver.check()?;
                driver.core.unlink(id)?;
                driver.links.transports.remove(&id);
            }
            Self::Connected(owner) => {
                let owner = live(owner)?;
                let mut state = owner.state();
                state.core.unlink(id)?;
                state.links.transports.remove(&id);
                owner.changed.send_replace(());
            }
        }
        Ok(())
    }

    pub(super) async fn started(&self, id: LinkedSendId, signal: &Cancel, target: &str) -> Result<(), Error> {
        match self {
            Self::Managed(owner) => {
                let owner = live(owner)?;
                let mut driver = owner.lock().await;
                driver.check()?;
                driver.links.start(id, signal)?;
                driver.listeners.emit(&AgentTeamEvent::MemberRunStart(target.into()));
            }
            Self::Connected(owner) => {
                let owner = live(owner)?;
                {
                    let mut state = owner.state();
                    state.links.start(id, signal)?;
                    state.core.transport_start(target)?;
                }
                owner.publish();
            }
        }
        Ok(())
    }

    pub(super) async fn complete(
        &self,
        id: LinkedSendId,
        reply: (bool, Outcome),
        next: &mut Option<operation::Release>,
    ) -> Reply {
        match self {
            Self::Managed(owner) => live(owner)?.lock().await.complete_send(id, reply, next),
            Self::Connected(owner) => {
                let owner = live(owner)?;
                let end = {
                    let mut state = owner.state();
                    state.links.finished(id);
                    let end = state
                        .core
                        .settle_message(id, reply, owner.now())?
                        .ok_or(Error::Team(TeamError::Detached))?;
                    *next = state.links.resume(id, end.acknowledge, end.ready);
                    end.result
                };
                owner.publish();
                owner.changed.send_replace(());
                end
            }
        }
    }

    pub(super) async fn accepted(&self, id: LinkedSendId) -> Result<(), Error> {
        match self {
            Self::Managed(owner) => live(owner)?.lock().await.notify_accepted(id),
            Self::Connected(owner) => {
                let owner = live(owner)?;
                let mut state = owner.state();
                if state.links.accepted.remove(&id) {
                    state.core.confirm_message(id)?;
                }
                drop(state);
                owner.publish();
                Ok(())
            }
        }
    }
}

impl Links {
    pub(super) fn queue(
        &mut self,
        start: LinkedReservation,
        cancel: Cancel,
        (owner, permit, logger): (Owner, Option<Permit>, Option<Logger>),
    ) -> Result<oneshot::Receiver<Reply>, Error> {
        let transport = self
            .transports
            .get(&start.id.link())
            .cloned()
            .ok_or(Error::Team(TeamError::Detached))?;
        let call = operation::Call {
            id: start.id,
            owner,
            permit,
            logger,
            transport,
            cancel,
        };
        let (pending, result) = call.launch(start.timeout);
        self.pending.insert(start.id, pending);
        drop(self.release(start.ready));
        Ok(result)
    }

    fn release(&mut self, next: Option<LinkedWork>) -> Option<operation::Release> {
        let work = next?;
        self.pending.get_mut(&work.id)?.activate(work)
    }

    fn start(&mut self, id: LinkedSendId, signal: &Cancel) -> Result<(), Error> {
        if let Some(reason) = signal.reason() {
            return Err(Error::Cancelled { reason: reason.into() });
        }
        self.pending
            .get_mut(&id)
            .ok_or(Error::Team(TeamError::Detached))?
            .mark_started();
        Ok(())
    }

    pub(super) fn finished(&mut self, id: LinkedSendId) {
        if let Some(mut pending) = self.pending.remove(&id) {
            pending.finished();
        }
    }

    pub(super) fn resume(
        &mut self,
        id: LinkedSendId,
        acknowledge: bool,
        ready: Option<LinkedWork>,
    ) -> Option<operation::Release> {
        if acknowledge {
            self.accepted.insert(id);
        }
        self.release(ready)
    }

    pub(in crate::agent::team) fn stop(&self, link: Option<LinkId>, reason: &str) -> Vec<Cancel> {
        self.pending
            .iter()
            .filter(|(id, _)| link.is_none_or(|l| l == id.link()))
            .map(|(_, pending)| pending.request_stop(reason))
            .collect()
    }
}

impl AgentTeam {
    /// Register a transport with the same admission and delivery bounds as the local sessions.
    pub async fn link_agent<T: LinkedAgentTransport>(
        &self,
        options: LinkAgentOptions<T>,
    ) -> Result<LinkedAgent, Error> {
        let shared = self.shared();
        let (peer, transport) = options.into_parts();
        let id = {
            let mut state = shared.state();
            let id = state.core.link_agent(peer, shared.now())?;
            state
                .links
                .transports
                .insert(id, Arc::new(Mutex::new(Box::new(transport))));
            id
        };
        shared.publish();
        Ok(LinkedAgent {
            owner: Owner::Connected(Arc::downgrade(shared)),
            id,
        })
    }
}

impl<T: LinkedAgentTransport> LinkAgentOptions<T> {
    pub(super) fn into_parts(self) -> (PeerDescription, T) {
        let Self {
            name,
            description,
            transport,
        } = self;
        let peer = PeerDescription {
            name,
            description,
            agent_id: transport.agent_id().to_owned(),
            protocol: transport.protocol().to_owned(),
        };
        (peer, transport)
    }
}

impl Shared {
    pub(in crate::agent::team) async fn send(self: &Arc<Self>, start: LinkedReservation, cancel: Cancel) -> Reply {
        let owner = Owner::Connected(Arc::downgrade(self));
        let rx = self.state().links.queue(start, cancel, (owner, None, None))?;
        rx.await.map_err(|_| Error::Team(TeamError::Closed))?
    }
}
