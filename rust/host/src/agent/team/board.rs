//! Direct and model writes share the same reservation. A lifecycle callback may read the board.
use super::{
    Cancel, CollaborationBoardSnapshot, CollaborationTaskView, CreateCollaborationTask, Driver, Error, Member,
    Resources, TaskFilter, Team, TeamError, UpdateCollaborationTask,
    resident::{BoardEdit, Pause, TaskControl, TaskDecision},
};
use crate::core::run_engine::agent::{Moment, Receipts};
use std::sync::{Arc, Weak};
use tokio::sync::Mutex;

type Owner = Weak<Mutex<Driver>>;
pub(super) struct Queue {
    pending: Mutex<bool>,
    closed: Cancel,
}
impl Default for Queue {
    fn default() -> Self {
        Self {
            pending: Mutex::new(false),
            closed: Cancel::new(),
        }
    }
}

fn driver(owner: &Owner) -> Result<Arc<Mutex<Driver>>, Error> {
    owner.upgrade().ok_or(Error::Team(TeamError::Dropped))
}

impl Queue {
    pub(super) fn close(&self) {
        self.closed.cancel("team closed");
    }

    async fn submit(
        &self,
        owner: &Owner,
        member: Member,
        change: (BoardEdit, Moment),
    ) -> Result<CollaborationTaskView, Error> {
        let mut pending = self.pending.lock().await;
        let (mut decision, host) = {
            let handle = driver(owner)?;
            let mut team = handle.lock().await;
            team.check()?;
            // A cancelled future dropped the previous edit between dispatch and settlement.
            if std::mem::take(&mut *pending) {
                team.core.discard_task()?;
            }
            let decision = team.core.edit_task(member, change.0, change.1)?;
            (decision, team.port(member).host.clone())
        };
        loop {
            match decision {
                TaskDecision::Published(task, batch) => {
                    let handle = driver(owner)?;
                    handle.lock().await.drive(*batch).await?;
                    return Ok(task);
                }
                TaskDecision::Consult(batch) => {
                    *pending = true;
                    let call = host.handlers.fire(*batch)?;
                    let reply = tokio::select! {
                        biased;
                        _=self.closed.cancelled()=>return Err(Error::Team(TeamError::Closed)),
                        reply=call=>reply,
                    };
                    let handle = driver(owner)?;
                    let mut team = handle.lock().await;
                    team.check()?;
                    *pending = false;
                    decision = team.core.resolve_task(reply)?;
                }
            }
        }
    }
}

pub(super) enum Job {
    Store(super::store::Job),
    Task(Owner, Arc<Queue>, Member, TaskControl),
}
impl Job {
    pub(super) fn bind(driver: &Driver, member: Member, wait: Option<&mut Pause>) -> Result<Option<Self>, Error> {
        let Some(wait) = wait else { return Ok(None) };
        if let Some(control) = wait.task.take() {
            return Ok(Some(Self::Task(
                driver.owner.clone(),
                driver.board.clone(),
                member,
                control,
            )));
        }
        wait.store
            .take()
            .map(|tool| super::store::Job::bind(driver, tool).map(Self::Store))
            .transpose()
    }

    pub(super) async fn perform(self, host: &Resources) -> Result<Receipts, Error> {
        match self {
            Self::Store(job) => job.perform(host).await,
            Self::Task(owner, queue, member, control) => {
                let (continuation, parsed, stamp) = control.split();
                let result = match parsed {
                    Ok(edit) => queue.submit(&owner, member, (edit, stamp)).await,
                    Err(error) => Err(error),
                };
                continuation.finish(result, host.clock.now())
            }
        }
    }
}

/// Live access to one team's collaboration board. Enable it with [super::TeamOptions::collaboration].
pub struct CollaborationBoard<'a>(&'a Team);
impl Team {
    /// Access the task board. Calls fail when collaboration was disabled at construction.
    pub fn board(&self) -> CollaborationBoard<'_> {
        CollaborationBoard(self)
    }
}

impl CollaborationBoard<'_> {
    /// A copy of every committed task. Pending hook decisions are excluded.
    pub async fn snapshot(&self) -> Result<CollaborationBoardSnapshot, Error> {
        self.0.inner.lock().await.core.task_snapshot()
    }
    /// List all committed tasks, including their readiness.
    pub async fn list(&self) -> Result<Vec<CollaborationTaskView>, Error> {
        self.list_matching(&TaskFilter::default()).await
    }
    /// Select committed tasks by id and status in creation order.
    pub async fn list_matching(&self, filter: &TaskFilter) -> Result<Vec<CollaborationTaskView>, Error> {
        self.0.inner.lock().await.core.tasks(filter)
    }
    /// Submit a new task as a local member and wait for TaskCreated handlers.
    pub async fn create(&self, actor: &str, task: CreateCollaborationTask) -> Result<CollaborationTaskView, Error> {
        self.edit(actor, task.into()).await
    }
    /// Apply one revision-checked edit and wait for TaskCompleted handlers when applicable.
    pub async fn update(&self, actor: &str, edit: UpdateCollaborationTask) -> Result<CollaborationTaskView, Error> {
        self.edit(actor, edit.into()).await
    }
    async fn edit(&self, actor: &str, edit: BoardEdit) -> Result<CollaborationTaskView, Error> {
        let team = self.0.inner.lock().await;
        let member = team
            .core
            .member(actor)
            .ok_or_else(|| Error::host(format!("unknown team member '{actor}'")))?;
        let now = team.now();
        let queue = team.board.clone();
        drop(team);
        queue.submit(&Arc::downgrade(&self.0.inner), member, (edit, now)).await
    }
}
