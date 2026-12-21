//! Storage controls visibility. A pending write has no effect on queries or mail.
use super::{BYTES, Binding, Data, Entry, ITEMS, Result};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) enum Stage {
    Local(Entry),
    Pending(Value),
}
pub(super) enum Change {
    Loaded(Data),
    Publish(Entry, usize),
    Unchanged,
}
pub(super) trait BoardBackend: Send + Sync {
    fn durable(&self) -> bool;
    fn ready(&self) -> Result<()>;
    fn load(&mut self) -> Result<Value>;
    fn stage(&mut self, data: &Data, entry: Entry, size: usize) -> Result<Stage>;
    fn receipt(&mut self, id: u32, result: Value) -> Result<Change>;
}
pub(super) struct Local;
impl BoardBackend for Local {
    fn durable(&self) -> bool {
        false
    }
    fn ready(&self) -> Result<()> {
        Ok(())
    }
    fn load(&mut self) -> Result<Value> {
        Ok(Value::Null)
    }
    fn stage(&mut self, _: &Data, entry: Entry, _: usize) -> Result<Stage> {
        Ok(Stage::Local(entry))
    }
    fn receipt(&mut self, _: u32, _: Value) -> Result<Change> {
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
    fn issue(&mut self, op: Pending, mut request: Value) -> Result<Value> {
        if self.pending.is_some() {
            return Err("board store busy");
        }
        self.ticket = self.ticket.checked_add(1).ok_or("board ticket overflow")?;
        let fields = request.as_object_mut().ok_or("invalid board store request")?;
        fields.insert("id".into(), json!(self.ticket));
        fields.insert("key".into(), json!(self.key));
        self.pending = Some(op);
        Ok(json!({"board":true,"request":request}))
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
fn item(index: usize, entry: &Entry) -> Result<Value> {
    let content = serde_json::to_string(entry).map_err(|_| "invalid board record")?;
    Ok(json!({"id":format!("board:{}",index+1),"kind":"fact","content":content,
        "createdAt":entry.at,"updatedAt":entry.at}))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u8,
    items: Vec<Value>,
}
fn restore(snapshot: Value) -> Result<Data> {
    let Snapshot { version, items } = serde_json::from_value(snapshot).map_err(|_| "invalid board snapshot")?;
    if version != 1 || items.len() > ITEMS {
        return Err("invalid board snapshot");
    }
    let mut data = Data::default();
    for (index, value) in items.into_iter().enumerate() {
        let text = value
            .get("content")
            .and_then(Value::as_str)
            .filter(|s| s.len() <= BYTES)
            .ok_or("missing board record")?;
        let entry: Entry = super::parse(text)?;
        let size = data.validate(&entry)?;
        if item(index, &entry)? != value {
            return Err("invalid board envelope");
        }
        data.apply(entry, size);
    }
    Ok(data)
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
    fn load(&mut self) -> Result<Value> {
        if matches!(self.state, State::Unloaded) {
            return self.issue(Pending::Load, json!({"action":"load","maxItems":ITEMS}));
        }
        self.ready()?;
        Ok(Value::Null)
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
        let request =
            json!({"action":"commit","input":{"expectedRevision":revision,"snapshot":{"version":1,"items":items}}});
        self.issue(Pending::Save(entry, size), request).map(Stage::Pending)
    }
    fn receipt(&mut self, id: u32, mut result: Value) -> Result<Change> {
        if id != self.ticket {
            return Err("stale board receipt");
        }
        let status = result.get_mut("status").map(Value::take);
        let status = status.as_ref().and_then(Value::as_str);
        let aborted = result.pointer("/facts/callerAborted") == Some(&Value::Bool(true));
        let revision = result
            .get("revision")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() <= 1024 && s.trim() == *s)
            .map(str::to_owned);
        match self.pending.take().ok_or("unexpected board receipt")? {
            Pending::Load => {
                if aborted {
                    return Err("board load cancelled");
                }
                match status {
                    Some("loaded")
                        if let Some(rev) = revision
                            && let Some(snapshot) = result.get_mut("snapshot")
                            && let Ok(data) = restore(snapshot.take()) =>
                    {
                        self.state = State::Ready(Some(rev));
                        return Ok(Change::Loaded(data));
                    }
                    Some("not-found") => self.state = State::Ready(None),
                    _ => self.failed()?,
                }
                Ok(Change::Unchanged)
            }
            Pending::Save(entry, size) => {
                if status == Some("committed")
                    && !aborted
                    && let Some(rev) = revision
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
