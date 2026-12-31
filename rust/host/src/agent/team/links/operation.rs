//! There is one deadline per send. A queued job competes for it even while an earlier send is active.
use super::{
    AgentTeamEvent, Cancel, Driver, Error, LinkedAgentSendInput, LinkedSendId, LinkedWork, Logger, Mutex, Outcome,
    Reply, Shared, Weak, oneshot,
};
use crate::runtime::Permit;
use std::{panic::AssertUnwindSafe, time::Duration};
use tokio::{
    task::JoinHandle,
    time::{Instant, sleep_until},
};

// A successor publishes its start (and any immediately ready answer) before the
// previous caller sees its receipt. A pending I/O operation never delays that caller.
pub(super) struct Release {
    polled: oneshot::Receiver<()>,
    committed: oneshot::Sender<()>,
}

#[derive(Default)]
struct Turn {
    started: bool,
    predecessor: Option<oneshot::Receiver<()>>,
    first_poll: Option<oneshot::Sender<()>>,
}

impl Turn {
    async fn delivered(mut self, successor: Option<Release>) -> Option<oneshot::Sender<()>> {
        self.first_poll.take();
        if let Some(wait) = self.predecessor {
            let _ = wait.await;
        }
        let next = successor?;
        let _ = next.polled.await;
        Some(next.committed)
    }
}
type Dispatch = (LinkedWork, Turn);

struct Finished(Cancel);
impl Drop for Finished {
    fn drop(&mut self) {
        self.0.cancel("settled");
    }
}

pub(super) struct Pending {
    settled: Cancel,
    ready: Option<oneshot::Sender<Dispatch>>,
    signal: Cancel,
    started: bool,
    task: Option<JoinHandle<()>>,
}

impl Pending {
    pub(super) fn request_stop(&self, reason: &str) -> Cancel {
        self.signal.cancel(reason);
        self.settled.clone()
    }

    pub(super) fn activate(&mut self, work: LinkedWork) -> Option<Release> {
        let sender = self.ready.take()?;
        let (poll, polled) = oneshot::channel();
        let (committed, wait) = oneshot::channel();
        let turn = Turn {
            started: false,
            predecessor: Some(wait),
            first_poll: Some(poll),
        };
        sender.send((work, turn)).ok()?;
        Some(Release { polled, committed })
    }

    pub(super) fn started(&self) -> bool {
        self.started
    }

    pub(super) fn finished(&mut self) {
        self.task.take();
    }

    pub(super) async fn stop(&mut self) {
        if let Some(task) = self.task.take() {
            self.signal.cancel("team closed");
            task.abort();
            let _ = task.await;
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            self.signal.cancel("team dropped");
            task.abort();
        }
    }
}

pub(super) struct Call {
    pub(super) id: LinkedSendId,
    pub(super) owner: Weak<Mutex<Driver>>,
    pub(super) transport: Shared,
    pub(super) cancel: Cancel,
    pub(super) permit: Option<Permit>,
    pub(super) logger: Option<Logger>,
}

impl Call {
    pub(super) fn launch(self, timeout: Option<Duration>) -> (Pending, oneshot::Receiver<Reply>) {
        let (tx, rx) = oneshot::channel();
        let (ready, work) = oneshot::channel();
        let signal = Cancel::new();
        let deadline = timeout.map(|d| Instant::now() + d);
        let settled = Cancel::new();
        let notify = Finished(settled.clone());
        let job = self.run(tx, work, (signal.clone(), deadline));
        (
            Pending {
                ready: Some(ready),
                signal,
                settled,
                task: Some(tokio::spawn(async move {
                    job.await;
                    drop(notify);
                })),
                started: false,
            },
            rx,
        )
    }

    async fn run(
        self,
        mut caller: oneshot::Sender<Reply>,
        work: oneshot::Receiver<Dispatch>,
        (signal, deadline): (Cancel, Option<Instant>),
    ) {
        let runtime = self.permit.as_ref().map(Permit::signal).unwrap_or_default();
        let mut turn = Turn::default();
        let attempt = guarded(self.perform(work, &signal, &mut turn));
        let outcome = tokio::select! {
            biased;
            ()=caller.closed()=>cancel(&signal,"linked send dropped"),
            reason=self.cancel.cancelled()=>cancel(&signal,reason),
            reason=runtime.cancelled()=>cancel(&signal,reason),
            ()=expire(deadline)=>cancel(&signal,super::super::resident::LINKED_TIMEOUT),
            reply=attempt=>reply,
        };
        if let Some(owner) = self.owner.upgrade() {
            let mut next = None;
            let result = owner
                .lock()
                .await
                .complete_send(self.id, (turn.started, outcome), &mut next);
            let committed = turn.delivered(next).await;
            let result = owner.lock().await.notify_accepted(self.id).and(result);
            let _ = caller.send(result);
            drop(committed);
        }
    }

    async fn perform(&self, work: oneshot::Receiver<Dispatch>, signal: &Cancel, turn: &mut Turn) -> Outcome {
        let (input, order) = tokio::select! {
            biased;
            reason = signal.cancelled() => return Err(Error::Cancelled {reason: reason.to_owned()}),
            input = work => input.map_err(|_| Error::Team(super::super::TeamError::Detached))?,
        };
        *turn = order;
        let mut transport = self.transport.lock().await;
        {
            let owner = self
                .owner
                .upgrade()
                .ok_or(Error::Team(super::super::TeamError::Closed))?;
            let mut driver = owner.lock().await;
            driver.check()?;
            if let Some(reason) = signal.reason() {
                return Err(Error::Cancelled {
                    reason: reason.to_owned(),
                });
            }
            let pending = driver
                .links
                .pending
                .get_mut(&self.id)
                .ok_or(Error::Team(super::super::TeamError::Detached))?;
            turn.started = true;
            pending.started = true;
            driver
                .listeners
                .emit(&AgentTeamEvent::MemberRunStart(input.target.clone()));
        }
        let logger = self.logger.clone().map(|logger| {
            logger
                .field("teamId", input.team_id.clone())
                .field("messageId", input.message_id.clone())
                .field("member", input.target)
        });
        let mut send = transport.run(LinkedAgentSendInput {
            team_id: input.team_id,
            message_id: input.message_id,
            sender: input.sender,
            sender_agent_id: input.sender_agent_id,
            content: input.content,
            signal: signal.clone(),
            logger,
        });
        std::future::poll_fn(|cx| {
            let outcome = send.as_mut().poll(cx);
            if outcome.is_pending() {
                turn.first_poll.take();
            }
            outcome
        })
        .await
    }
}

async fn guarded(job: impl Future<Output = Outcome>) -> Outcome {
    let mut job = std::pin::pin!(job);
    std::future::poll_fn(|cx| {
        std::panic::catch_unwind(AssertUnwindSafe(|| job.as_mut().poll(cx)))
            .unwrap_or_else(|_| std::task::Poll::Ready(Err(Error::host("linked transport panicked"))))
    })
    .await
}

fn cancel(signal: &Cancel, reason: &str) -> Outcome {
    signal.cancel(reason);
    Err(Error::Cancelled { reason: reason.into() })
}

async fn expire(deadline: Option<Instant>) {
    match deadline {
        Some(at) => sleep_until(at).await,
        None => std::future::pending().await,
    }
}
