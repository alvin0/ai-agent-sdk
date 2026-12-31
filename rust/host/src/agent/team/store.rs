//! Calls to application stores are serialized in admission order. Only the store gate,
//! never a coordinator guard, is retained across application work.
use super::resident::{StoreTicket, StoreTool, TeamStoreCommand, TeamStoreResult, TeamStoreStep};
use super::{Cancel, Driver, Error, Team, TeamBuilder, TeamError, TeamStoreOptions};
use crate::{
    MemoryStore, StoredMemory,
    core::run_engine::agent::{Receipts, StoreOperation},
};
use std::sync::{Arc, Weak};
use tokio::sync::Mutex;

type Owner = Weak<Mutex<Driver>>;
pub(super) type Binding = (TeamStoreOptions, Arc<dyn MemoryStore>);

impl TeamBuilder {
    /// Persist shared notes, including model writes, under this team's namespace and id.
    /// Without a store, enabled memory is local. A binding enables default limits if none were set.
    /// Choose a stable [Self::id] to reopen the journal. First use loads it asynchronously.
    pub fn memory_store(mut self, options: TeamStoreOptions, store: impl MemoryStore + 'static) -> Self {
        self.memory = Some((options, Arc::new(store)));
        self
    }
}

pub(super) struct Queue {
    memory: Option<Arc<dyn MemoryStore>>,
    board: Option<Arc<dyn MemoryStore>>,
    closed: Cancel,
    pending: Mutex<Option<StoreTicket>>,
}

enum Reply {
    Loaded(Option<StoredMemory>),
    Committed(String),
    Failed,
    Cancelled,
}

impl Reply {
    fn complete(self, ticket: StoreTicket) -> TeamStoreCommand {
        match self {
            Self::Loaded(row) => ticket.loaded(row),
            Self::Committed(rev) => ticket.committed(rev),
            Self::Failed => ticket.failed(false),
            Self::Cancelled => ticket.failed(true),
        }
    }
}

impl Queue {
    pub(super) fn open(memory: Option<Arc<dyn MemoryStore>>, board: Option<Arc<dyn MemoryStore>>) -> Option<Arc<Self>> {
        if memory.is_none() && board.is_none() {
            return None;
        }
        Some(Arc::new(Self {
            memory,
            board,
            closed: Cancel::new(),
            pending: Mutex::new(None),
        }))
    }
    pub(super) fn stop(&self) {
        self.closed.cancel("team closed");
    }

    async fn perform(&self, board: bool, operation: StoreOperation) -> Reply {
        let Some(store) = (if board { &self.board } else { &self.memory }) else {
            return Reply::Failed;
        };
        let call = async {
            match operation {
                StoreOperation::Load { key, max_items } => store.load(key, max_items).await.map(Reply::Loaded),
                StoreOperation::Commit { key, input } => store.commit(key, input).await.map(Reply::Committed),
            }
        };
        tokio::select! {
            biased;
            _=self.closed.cancelled()=>Reply::Cancelled,
            reply=call=>reply.unwrap_or(Reply::Failed),
        }
    }
    pub(super) async fn submit(&self, owner: &Owner, op: TeamStoreCommand) -> Result<TeamStoreResult, Error> {
        let mut pending = self.pending.lock().await;
        let mut step = {
            let handle = owner.upgrade().ok_or(Error::Team(TeamError::Dropped))?;
            let mut team = handle.lock().await;
            team.check()?;
            // A caller dropped its future between dispatch and delivery. A write may have reached
            // the store. Retire its ticket before any other operation can reuse the journal.
            if let Some(ticket) = pending.take() {
                team.core.store_step(ticket.failed(true))?;
            }
            team.core.store_step(op)?
        };
        loop {
            let (ticket, operation) = match step {
                TeamStoreStep::Done(answer) => return Ok(answer),
                TeamStoreStep::Call(ticket, operation) => (ticket, operation),
            };
            let board = ticket.board();
            *pending = Some(ticket);
            let reply = self.perform(board, operation).await;
            let handle = owner.upgrade().ok_or(Error::Team(TeamError::Dropped))?;
            let mut team = handle.lock().await;
            let ticket = pending.take().ok_or_else(|| Error::host("missing team store ticket"))?;
            step = team.core.store_step(reply.complete(ticket))?;
        }
    }
}

pub(super) struct Job {
    queue: Arc<Queue>,
    owner: Owner,
    tool: StoreTool,
}

impl Job {
    pub(super) fn bind(driver: &Driver, tool: StoreTool) -> Result<Self, Error> {
        let queue = driver.stores.clone().ok_or_else(|| Error::host("missing team store"))?;
        Ok(Self {
            queue,
            owner: driver.owner.clone(),
            tool,
        })
    }
    pub(super) async fn perform(self, host: &super::Resources) -> Result<Receipts, Error> {
        let (op, continuation) = self.tool.split();
        let result = self.queue.submit(&self.owner, op).await?;
        continuation.finish(result, host.clock.now())
    }
}

impl Team {
    pub(super) async fn open_stores(&self, cancel: Option<&Cancel>) -> Result<(), Error> {
        let Some(queue) = &self.stores else {
            return Ok(());
        };
        let ready = async {
            queue
                .submit(&Arc::downgrade(&self.inner), TeamStoreCommand::open())
                .await?
                .finish()
        };
        let Some(signal) = cancel else {
            return ready.await;
        };
        tokio::select! {
            biased;
            reason=signal.cancelled()=>Err(Error::Cancelled{reason:reason.to_owned()}),
            result=ready=>result,
        }
    }

    pub(super) async fn write_note(&self, note: super::ManagedMemoryNote) -> Result<(), Error> {
        let mut team = self.inner.lock().await;
        let now = team.now();
        let Some(queue) = &self.stores else {
            return team.core.consolidate(note, now);
        };
        drop(team);
        queue
            .submit(&Arc::downgrade(&self.inner), TeamStoreCommand::note(note, now))
            .await?
            .finish()
    }
}
