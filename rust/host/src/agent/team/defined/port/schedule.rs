//! The wake owner and the caller share one session interface. A dropped owner stops its calls.
use super::super::{
    super::{AgentMemberOutcome, TeamError, progress::RunDelivery},
    Shared,
    run::Port,
    stream::Invocation,
};
use super::{Cancel, Error, Response, TeamInvocation, TeamSessionPort, resident};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Receipt {
    response: Option<Response>,
    terminal: Option<RunDelivery>,
}

type ResultSlot = Arc<Mutex<Receipt>>;

impl Receipt {
    async fn emit(end: ResultSlot, terminal: bool, batch: Option<RunDelivery>) -> Result<(), Error> {
        if terminal {
            end.lock().unwrap_or_else(|e| e.into_inner()).terminal = batch;
        } else if let Some(batch) = batch {
            batch.perform().await;
        }
        Ok(())
    }
}

pub(in crate::agent::team::defined) struct Scheduled {
    pub(super) owner: std::sync::Weak<Shared>,
    action: resident::Activity,
    receipt: ResultSlot,
}

impl Scheduled {
    pub(super) async fn execute(self, shared: Arc<Shared>, slot: u32, port: Port) -> Result<AgentMemberOutcome, Error> {
        let mut session = port.lock().await;
        let mut turn = Invocation::new(&shared, slot, self.action);
        let answer = turn.run(&mut session, None, shared.changed.subscribe()).await;
        let outcome = AgentMemberOutcome::from_response(&answer);
        let mut end = self.receipt.lock().unwrap_or_else(|e| e.into_inner());
        end.terminal = turn.defer();
        end.response = Some(answer?);
        Ok(outcome)
    }
}

impl Shared {
    pub(in crate::agent::team::defined) fn member(&self, slot: u32) -> Result<Arc<dyn TeamSessionPort>, Error> {
        self.state()
            .members
            .get(&slot)
            .cloned()
            .ok_or(Error::Team(TeamError::Detached))
    }

    pub(in crate::agent::team::defined) async fn serve(self: Arc<Self>, slot: u32, done: Cancel) {
        loop {
            if self.pending_turn(slot).await.is_err() {
                self.state().core.interrupted(slot);
                self.publish();
            }
            let more = self.state().core.delivered(slot);
            self.changed.send_replace(());
            if !more {
                break;
            }
        }
        done.cancel("wake delivered");
    }

    async fn pending_turn(self: &Arc<Self>, slot: u32) -> Result<(), Error> {
        let session = self.member(slot)?;
        let Some(action) = self.admission(slot, session.as_ref()).await? else {
            return Ok(());
        };
        self.publish();
        let receipt = ResultSlot::default();
        let deadline = action.deadline;
        let call = self.invocation(action, receipt.clone());
        let answer = self.finish_pending(session.as_ref(), call, deadline).await;
        let end = std::mem::take(&mut *receipt.lock().unwrap_or_else(|e| e.into_inner()));
        let _ = self.state().core.settle_port(slot, answer, (end.response, self.now()));
        self.publish();
        self.changed.send_replace(());
        if let Some(terminal) = end.terminal {
            terminal.perform().await;
        }
        Ok(())
    }

    fn invocation(self: &Arc<Self>, action: resident::Activity, receipt: ResultSlot) -> TeamInvocation {
        let mut call = TeamInvocation::default().with_cancel(action.stop.clone());
        if let Some(observer) = action.observer.receiver(self.observer.clone(), None, None) {
            let member = action.member.clone();
            let saved = receipt.clone();
            call = call.on_event(move |event| {
                let terminal = resident::Activity::terminal(&event);
                let batch = observer.batch(&member, vec![event]);
                Receipt::emit(saved.clone(), terminal, batch)
            });
        }
        call.scheduled = Some(Scheduled {
            owner: Arc::downgrade(self),
            action,
            receipt,
        });
        call
    }

    async fn finish_pending(
        &self,
        session: &dyn TeamSessionPort,
        call: TeamInvocation,
        deadline: Option<std::time::Duration>,
    ) -> Result<AgentMemberOutcome, Error> {
        let signal = call.signal().clone();
        let mut answer = session.run_pending(call);
        let reason = tokio::select! {
            biased;
            reason=self.stop.cancelled()=>reason,
            reason=signal.cancelled()=>reason,
            ()=self.timer(deadline)=>"team operation timeout",
            outcome=&mut answer=>return outcome,
        };
        signal.cancel(reason);
        let limit = self.state().core.disposal_deadline().duration();
        let _ = tokio::time::timeout(limit, answer).await;
        Err(Error::Cancelled {
            reason: reason.to_owned(),
        })
    }
}
