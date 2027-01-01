//! Each worker owns its task. No host callback runs under the session table lock.
use super::ServerReply;
use super::{
    A2aError, Active, Arc, Duration, Instant, Job, Key, Mutex, Publisher, Result, Scope, SessionCell, Slot, Task,
    TaskContext, TaskOutcome, TaskState, TaskStore, Ticket, UserMessage, Worker, oneshot,
};
use crate::IntegrationStatus;
use tokio::time::{timeout, timeout_at};

pub(super) fn finish(log: &Mutex<Option<Scope>>, status: IntegrationStatus) {
    let scope = log.lock().ok().and_then(|mut log| log.take());
    if let Some(scope) = scope {
        scope.finish(status);
    }
}
type Ready = (SessionCell, UserMessage);

// A Tokio runtime can be shut down before the first poll. Own the reservation in the
// future itself so even an unpolled worker closes the event stream and advances the FIFO.
struct Reservation<S: TaskStore> {
    worker: Worker<S>,
    task: Option<String>,
}

impl<S: TaskStore> Drop for Reservation<S> {
    fn drop(&mut self) {
        if let Some(id) = self.task.take() {
            self.worker.release(&id, None);
        }
    }
}

impl<S: TaskStore> Worker<S> {
    pub(super) fn start(self, job: Job)
    where
        S: 'static,
    {
        let end = Instant::now() + Duration::from_millis(self.options.task_timeout_ms.into());
        let mut reservation = Reservation {
            worker: self,
            task: Some(job.context.task.id.clone()),
        };
        tokio::spawn(async move {
            let result = reservation.worker.process(&job, end).await;
            if let Some(id) = reservation.task.take() {
                let task = match &result {
                    Ok(Some(ServerReply::Task(task))) => Some(task),
                    _ => None,
                };
                reservation.worker.release(&id, task);
            }
            let _published = job.result.send(result);
        });
    }

    async fn process(&self, job: &Job, end: Instant) -> Result<Option<ServerReply>> {
        let ctx = &job.context;
        let result = self.execute(job, end).await;
        let status = match &result {
            Ok(Some(
                ServerReply::Message(_)
                | ServerReply::Task(Task {
                    state: TaskState::Completed,
                    ..
                }),
            )) => IntegrationStatus::Success,
            _ if ctx.signal.reason().is_some() => IntegrationStatus::Aborted,
            _ => IntegrationStatus::Error,
        };
        finish(&job.log, status);
        result
    }

    pub(super) async fn drive(&self, job: &Job, end: Instant) -> Result<Task> {
        let ctx = job.context.clone();
        let ready = async {
            tokio::select! {
                biased;
                _=ctx.signal.cancelled()=>Err(TaskOutcome::Canceled),
                result=timeout_at(end,self.acquire(&ctx))=>match result {
                    Ok(Ok(ready))=>Ok(ready),
                    Ok(Err(error))=>Err(self.failed(&ctx,error).await),
                    Err(_)=>Err(self.expired(&ctx).await),
                },
            }
        };
        let store = Publisher(self.store.clone(), job.bus.clone());
        let run = |started| self.run(&ctx, started, end);
        ctx.task
            .clone()
            .queued(&store, &ctx.caller, (&self.name, ready, run))
            .await
    }

    async fn acquire(&self, ctx: &Arc<TaskContext>) -> Result<Ready> {
        crate::core::a2a::server::authenticate(self.options.require_authenticated, ctx.caller.is_authenticated())?;
        self.options.input(&ctx.input)?;
        let owner = (self.owner)(ctx.clone()).await?;
        owner.validate()?;
        let input = crate::core::a2a::definition::message(&ctx.input, &ctx.task)?;
        let key = (owner, ctx.task.context_id.clone());
        let (session, wait) = self.enqueue(key, &ctx.task.id)?;
        wait.await.map_err(|_| A2aError("A2A queue closed".into()))?;
        let mut slot = session.lock().await;
        slot.acquire(|| (self.create)(ctx.clone())).await?;
        drop(slot);
        Ok((session, input))
    }

    async fn run(&self, ctx: &Arc<TaskContext>, (session, input): Ready, end: Instant) -> TaskOutcome {
        let execution = async {
            let mut slot = session.lock().await;
            let session = slot.session().ok_or_else(|| A2aError("Missing A2A session".into()))?;
            let response = session
                .run_with_cancel(input, ctx.signal.clone())
                .await
                .map_err(|e| A2aError(e.to_string()))?;
            self.options.output(&response.text)?;
            Ok(response.text)
        };
        match timeout_at(end, execution).await {
            _ if ctx.signal.reason().is_some() => TaskOutcome::Canceled,
            Ok(Ok(answer)) => TaskOutcome::Completed(answer),
            Ok(Err(error)) => self.failed(ctx, error).await,
            Err(_) => self.expired(ctx).await,
        }
    }

    async fn failed(&self, ctx: &Arc<TaskContext>, error: A2aError) -> TaskOutcome {
        let public = self.options.failure(&error);
        let handler = self.report.clone();
        let info = ctx.clone();
        let work = tokio::spawn(async move { handler(error, info).await });
        let _observed = timeout(Duration::from_millis(self.options.observer_timeout_ms.into()), work).await;
        TaskOutcome::Failed(public)
    }

    pub(super) async fn expired(&self, ctx: &Arc<TaskContext>) -> TaskOutcome {
        let message = "The operation was aborted due to timeout";
        ctx.signal.cancel(message);
        self.failed(ctx, A2aError(message.into())).await
    }

    fn enqueue(&self, key: Key, id: &str) -> Result<(SessionCell, oneshot::Receiver<()>)> {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| A2aError("A2A session lock failed".into()))?;
        sessions.slots.retain(|_, slot| {
            crate::core::a2a::capacity::retain_session(
                !slot.order.is_empty(),
                slot.last.elapsed(),
                self.options.session_ttl_ms,
            )
        });
        self.options
            .session(sessions.slots.len(), sessions.slots.get(&key).map(Slot::count))?;
        let active = sessions
            .active
            .get_mut(id)
            .ok_or_else(|| A2aError("Missing A2A task".into()))?;
        active.key = Some(key.clone());
        let slot = sessions.slots.entry(key).or_insert_with(|| Slot {
            last: Instant::now(),
            order: Default::default(),
            session: Arc::new(tokio::sync::Mutex::new(crate::core::a2a::opening::Opening::Vacant)),
        });
        let (ready, wait) = oneshot::channel();
        slot.order.push_back(Ticket {
            id: id.into(),
            ready: Some(ready),
        });
        slot.advance();
        Ok((slot.session.clone(), wait))
    }

    fn release(&self, id: &str, task: Option<&Task>) {
        let Ok(mut sessions) = self.sessions.lock() else { return };
        let Some(Active { finished, key, .. }) = sessions.active.remove(id) else {
            return;
        };
        if finished.receiver_count() > 0 {
            let _sent = finished.send(task.cloned());
        }
        let Some(key) = key else { return };
        let Some(slot) = sessions.slots.get_mut(&key) else {
            return;
        };
        slot.last = Instant::now();
        slot.order.retain(|ticket| ticket.id != id);
        slot.advance();
        if slot.session.try_lock().is_ok_and(|s| s.retire(slot.order.is_empty())) {
            let retired = sessions.slots.remove(&key);
            // A future's destructor may call the host. Release the table first.
            drop(sessions);
            drop(retired);
        }
    }
}
