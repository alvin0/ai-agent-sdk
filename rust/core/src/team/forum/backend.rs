//! Storage controls visibility. A pending write has no effect on queries or mail.
use super::{BYTES, Binding, Data, Entry, ITEMS, Result};
use super::{Receipt, Step};
use crate::{
    run_engine::agent::{MemorySnapshot, MemoryWrite, StoreOperation},
    team::{
        journal::{Request, RestoredItem},
        memory::Kind,
    },
};
use serde_json::Value;

pub(super) enum Stage {
    Local(Entry),
    Pending(Step),
}
pub(super) enum Change {
    Loaded(Data),
    Publish(Entry, usize),
    Unchanged,
}
pub(super) trait BoardBackend: Send + Sync {
    fn durable(&self) -> bool;
    fn ready(&self) -> Result<()>;
    fn load(&mut self) -> Result<Step>;
    fn stage(&mut self, data: &Data, entry: Entry, size: usize) -> Result<Stage>;
    fn receipt(&mut self, id: u32, result: Receipt) -> Result<Change>;
}
pub(super) struct Local;
impl BoardBackend for Local {
    fn durable(&self) -> bool {
        false
    }
    fn ready(&self) -> Result<()> {
        Ok(())
    }
    fn load(&mut self) -> Result<Step> {
        Ok(Step::Ready(Value::Null))
    }
    fn stage(&mut self, _: &Data, entry: Entry, _: usize) -> Result<Stage> {
        Ok(Stage::Local(entry))
    }
    fn receipt(&mut self, _: u32, _: Receipt) -> Result<Change> {
        Err("unexpected board receipt")
    }
}
enum State {
    Unloaded,
    Ready(Option<String>),
    Failed,
    Offline,
}
enum Pending {
    Load,
    Save(Entry, usize),
}
pub(super) struct Store {
    key: String,
    required: bool,
    state: State,
    ticket: u32,
    pending: Option<Pending>,
}
impl Store {
    pub(super) fn new(binding: Binding, team: &str) -> Result<Self> {
        let (key, required) = binding.destination("ai-agent-sdk-team-board", team)?;
        Ok(Self {
            key,
            required,
            state: State::Unloaded,
            ticket: 0,
            pending: None,
        })
    }
    fn issue(&mut self, op: Pending, operation: StoreOperation) -> Result<Step> {
        if self.pending.is_some() {
            return Err("board store busy");
        }
        self.ticket = self.ticket.checked_add(1).ok_or("board ticket overflow")?;
        self.pending = Some(op);
        Ok(Step::Call {
            board: true,
            request: Request {
                id: self.ticket,
                operation,
            },
        })
    }
    fn failed(&mut self) -> Result<()> {
        if self.required {
            self.state = State::Failed;
            return Err("required board store failed");
        }
        self.state = State::Offline;
        Ok(())
    }
}
fn item(index: usize, entry: &Entry) -> Result<RestoredItem> {
    let content = serde_json::to_string(entry).map_err(|_| "invalid board record")?;
    Ok(RestoredItem {
        id: format!("board:{}", index + 1),
        kind: Kind::Fact,
        content,
        created_at: entry.at.clone(),
        updated_at: entry.at.clone(),
    })
}
fn restore(snapshot: MemorySnapshot) -> Result<Data> {
    let items = snapshot
        .into_journal()
        .filter(|rows| rows.len() <= ITEMS)
        .ok_or("invalid board snapshot")?;
    let mut data = Data::default();
    for (index, value) in items.into_iter().enumerate() {
        let text = &value.content;
        if text.len() > BYTES {
            return Err("missing board record");
        }
        let entry: Entry = super::parse(text)?;
        let size = data.validate(&entry)?;
        if item(index, &entry)? != value {
            return Err("invalid board envelope");
        }
        data.apply(entry, size);
    }
    Ok(data)
}
fn valid(s: &str) -> bool {
    !s.is_empty() && s.len() <= 1024 && s.trim() == s
}
impl BoardBackend for Store {
    fn durable(&self) -> bool {
        !matches!(self.state, State::Offline)
    }
    fn ready(&self) -> Result<()> {
        if self.pending.is_some() {
            return Err("board store busy");
        }
        match self.state {
            State::Ready(_) | State::Offline => Ok(()),
            _ => Err("board store unavailable"),
        }
    }
    fn load(&mut self) -> Result<Step> {
        if matches!(self.state, State::Unloaded) {
            return self.issue(
                Pending::Load,
                StoreOperation::Load {
                    key: self.key.clone(),
                    max_items: ITEMS,
                },
            );
        }
        self.ready()?;
        Ok(Step::Ready(Value::Null))
    }
    fn stage(&mut self, data: &Data, entry: Entry, size: usize) -> Result<Stage> {
        let revision = match &self.state {
            State::Offline => return Ok(Stage::Local(entry)),
            State::Ready(revision) => revision,
            _ => return Err("board store unavailable"),
        };
        let items = data
            .entries
            .iter()
            .chain(std::iter::once(&entry))
            .enumerate()
            .map(|(i, e)| item(i, e))
            .collect::<Result<Vec<_>>>()?;
        let input = MemoryWrite {
            expected_revision: revision.clone(),
            snapshot: MemorySnapshot::journal(items),
        };
        let request = StoreOperation::Commit {
            key: self.key.clone(),
            input,
        };
        self.issue(Pending::Save(entry, size), request).map(Stage::Pending)
    }
    fn receipt(&mut self, id: u32, result: Receipt) -> Result<Change> {
        if id != self.ticket {
            return Err("stale board receipt");
        }
        let aborted = matches!(result, Receipt::Failed { cancelled: true });
        match self.pending.take().ok_or("unexpected board receipt")? {
            Pending::Load => self.loaded(result, aborted),
            Pending::Save(entry, size) => {
                if let Receipt::Committed(rev) = result
                    && valid(&rev)
                    && !matches!(&self.state,State::Ready(Some(old)) if *old==rev)
                {
                    self.state = State::Ready(Some(rev));
                } else {
                    self.failed()?;
                }
                if aborted {
                    return Err("board write cancelled");
                }
                Ok(Change::Publish(entry, size))
            }
        }
    }
}

impl Store {
    fn loaded(&mut self, result: Receipt, aborted: bool) -> Result<Change> {
        if aborted {
            return Err("board load cancelled");
        }
        match result {
            Receipt::Loaded(rev, snapshot) if valid(&rev) => {
                if let Ok(data) = restore(snapshot) {
                    self.state = State::Ready(Some(rev));
                    return Ok(Change::Loaded(data));
                }
                self.failed()?;
            }
            Receipt::Missing => self.state = State::Ready(None),
            _ => self.failed()?,
        }
        Ok(Change::Unchanged)
    }
}
