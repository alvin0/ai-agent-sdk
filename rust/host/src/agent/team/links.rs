//! The team owns each transport. The core chooses what it receives next.
mod contract;
mod operation;
use super::{
    AgentMessage, AgentTeamEvent, Cancel, Delivery, Driver, Error, LinkedAgentMember, SendAgentMessageResult, Team,
    resident::{LinkId, LinkedReservation, LinkedSendId, LinkedWork, MessagePlan, PeerDescription},
};
use crate::observability::Logger;
pub use contract::{
    LinkAgentOptions, LinkedAgentResult, LinkedAgentResultKind, LinkedAgentSendInput, LinkedAgentTransport,
};
use std::{
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    sync::{Arc, Weak},
};
use tokio::sync::{Mutex, oneshot};

type Outcome = Result<LinkedAgentResult, Error>;
type Reply = Result<SendAgentMessageResult, Error>;
type Shared = Arc<Mutex<Box<dyn Transport>>>;

trait Transport: Send {
    fn run(&mut self, input: LinkedAgentSendInput) -> Pin<Box<dyn Future<Output = Outcome> + Send + '_>>;
}

impl<T: LinkedAgentTransport> Transport for T {
    fn run(&mut self, input: LinkedAgentSendInput) -> Pin<Box<dyn Future<Output = Outcome> + Send + '_>> {
        Box::pin(self.send(input))
    }
}

#[derive(Default)]
pub(super) struct Links {
    transports: BTreeMap<LinkId, Shared>,
    pending: BTreeMap<LinkedSendId, operation::Pending>,
    accepted: std::collections::BTreeSet<LinkedSendId>,
}

impl Links {
    pub(super) fn pending(&self) -> bool {
        !self.pending.is_empty()
    }
}

/// A link is a capability for exactly one registration. Dropping it leaves the link intact.
#[derive(Clone)]
pub struct LinkedAgent {
    owner: Weak<Mutex<Driver>>,
    id: LinkId,
}

impl LinkedAgent {
    fn driver(&self) -> Result<Arc<Mutex<Driver>>, Error> {
        self.owner.upgrade().ok_or(Error::Team(super::TeamError::Closed))
    }

    /// Latest availability, metadata and outcome.
    pub async fn view(&self) -> Result<LinkedAgentMember, Error> {
        let owner = self.driver()?;
        let driver = owner.lock().await;
        driver.check()?;
        driver.core.peer(self.id)
    }

    /// Remove an idle member. Fails without cancelling anything if a send is still pending.
    pub async fn unlink(&self) -> Result<(), Error> {
        let owner = self.driver()?;
        let mut driver = owner.lock().await;
        driver.check()?;
        driver.core.unlink(self.id)?;
        driver.links.transports.remove(&self.id);
        Ok(())
    }
}

/// Delivery choice and caller cancellation for one send. The deadline includes queue time.
pub struct SendMessageOptions {
    /// Wake a worker or leave a quiet message.
    pub delivery: Delivery,
    /// Signals cancellation before acceptance. A plain send has no caller cancellation.
    pub cancel: Cancel,
}

impl Team {
    /// Register a remote peer. Sends to this member run in order, independently of other members.
    pub async fn link_agent<T: LinkedAgentTransport>(
        &self,
        options: LinkAgentOptions<T>,
    ) -> Result<LinkedAgent, Error> {
        let LinkAgentOptions {
            name,
            description,
            transport,
        } = options;
        let peer = PeerDescription {
            name,
            description,
            agent_id: transport.agent_id().to_owned(),
            protocol: transport.protocol().to_owned(),
        };
        let mut driver = self.inner.lock().await;
        driver.core.check_attachment(driver.closed)?;
        let now = driver.now();
        let (id, member) = driver.core.link_agent(peer, now)?;
        driver
            .links
            .transports
            .insert(id, Arc::new(Mutex::new(Box::new(transport))));
        driver.listeners.emit(&AgentTeamEvent::MemberLinked(member));
        Ok(LinkedAgent {
            owner: driver.owner.clone(),
            id,
        })
    }

    /// Send using an explicit cancellation signal. The operation deadline includes time in the queue.
    pub async fn send_message_with_options(
        &self,
        addresses: (&str, &str),
        message: impl Into<AgentMessage>,
        SendMessageOptions { delivery, cancel }: SendMessageOptions,
    ) -> Reply {
        self.open_stores(Some(&cancel)).await?;
        let outcome = {
            let mut driver = self.inner.lock().await;
            driver.check()?;
            let now = driver.now();
            if let Some(reason) = cancel.reason() {
                return Err(Error::Cancelled { reason: reason.into() });
            }
            match driver
                .core
                .prepare_message(addresses, message.into(), (delivery, now))?
            {
                MessagePlan::Local(receipt, batch) => {
                    driver.drive(batch).await?;
                    return Ok(receipt);
                }
                MessagePlan::Linked(start) => driver.enqueue(start, cancel)?,
            }
        };
        outcome.await.map_err(|_| Error::Team(super::TeamError::Closed))?
    }
}

impl Driver {
    fn enqueue(&mut self, start: LinkedReservation, cancel: Cancel) -> Result<oneshot::Receiver<Reply>, Error> {
        let id = start.id;
        self.queue(start, cancel).inspect_err(|error| {
            let now = self.now();
            let _ = self.core.settle_message(id, (false, Err(error.clone())), now);
        })
    }

    fn queue(&mut self, start: LinkedReservation, cancel: Cancel) -> Result<oneshot::Receiver<Reply>, Error> {
        let transport = self
            .links
            .transports
            .get(&start.id.link())
            .cloned()
            .ok_or(Error::Team(super::TeamError::Detached))?;
        let owner = self.lead.host.owner.as_ref();
        let permit = owner.map(|gate| gate.acquire()).transpose()?;
        let logger = owner.and_then(|gate| gate.logger.clone());
        let call = operation::Call {
            id: start.id,
            owner: self.owner.clone(),
            transport,
            cancel,
            permit,
            logger,
        };
        let (pending, result) = call.launch(start.timeout);
        self.links.pending.insert(start.id, pending);
        drop(self.release(start.ready));
        Ok(result)
    }

    fn release(&mut self, next: Option<LinkedWork>) -> Option<operation::Release> {
        let work = next?;
        self.links.pending.get_mut(&work.id)?.activate(work)
    }

    fn complete_send(
        &mut self,
        id: LinkedSendId,
        reply: (bool, Outcome),
        next: &mut Option<operation::Release>,
    ) -> Reply {
        let now = self.now();
        if let Some(mut pending) = self.links.pending.remove(&id) {
            pending.finished();
        }
        let end = self
            .core
            .settle_message(id, reply, now)?
            .ok_or(Error::Team(super::TeamError::Detached))?;
        if let Some(event) = end.event {
            self.listeners.emit(&event);
        }
        self.publish();
        if end.acknowledge {
            self.links.accepted.insert(id);
        }
        *next = self.release(end.ready);
        end.result
    }

    fn notify_accepted(&mut self, id: LinkedSendId) -> Result<(), Error> {
        if self.links.accepted.remove(&id)
            && let Some(message) = self.core.confirm_message(id)?
        {
            self.listeners.emit(&AgentTeamEvent::MessageAccepted(message));
        }
        Ok(())
    }

    pub(super) fn signal_links(&self, link: Option<LinkId>, reason: &str) -> Result<Vec<(String, Cancel)>, Error> {
        self.links
            .pending
            .iter()
            .filter(|(id, _)| link.is_none_or(|target| target == id.link()))
            .map(|(id, pending)| Ok((self.core.peer(id.link())?.name, pending.request_stop(reason))))
            .collect()
    }

    pub(super) async fn close_links(&mut self) {
        while let Some(id) = self.links.accepted.first().copied() {
            let _ = self.notify_accepted(id);
        }
        for (id, mut pending) in std::mem::take(&mut self.links.pending) {
            let started = pending.started();
            pending.stop().await;
            let _ = self.complete_send(id, (started, Err(Error::Team(super::TeamError::Closed))), &mut None);
        }
        self.links.transports.clear();
    }
}
