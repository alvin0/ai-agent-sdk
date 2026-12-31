//! One journal per team. Publication occurs only after a successful CAS,
//! or a transition to local-only mode under best-effort persistence.
use super::{Memory, Note, Record, valid};
use crate::{
    run_engine::agent::{MemorySnapshot, MemoryWrite, StoreOperation},
    team::journal::{Receipt, Request, RestoredItem, Step},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Requirement {
    Required,
    BestEffort,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Scope {
    Team { namespace: String },
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Captured {
    binding_id: String,
    requirement: Requirement,
    scope: Scope,
    store: Store,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Store {
    kind: String,
    api_version: u32,
    load: String,
    commit: String,
}
/// Durable storage in a team namespace, required by default.
/// The namespace and team id determine the key. Use a stable team id to restore it.
#[derive(Clone, Debug)]
pub struct TeamStoreOptions {
    namespace: String,
    id: String,
    required: bool,
}

impl TeamStoreOptions {
    /// Use this namespace and binding id. A store failure stops the operation by default.
    pub fn new(namespace: impl Into<String>, binding_id: impl Into<String>) -> Self {
        Self {
            namespace: namespace.into(),
            id: binding_id.into(),
            required: true,
        }
    }

    /// Fall back to local state after a failed load or write. No further writes are attempted.
    pub fn best_effort(mut self) -> Self {
        self.required = false;
        self
    }
}

#[derive(Deserialize)]
#[serde(from = "Captured")]
pub(crate) struct Binding {
    options: TeamStoreOptions,
    store: Option<Store>,
}
impl From<Captured> for Binding {
    fn from(captured: Captured) -> Self {
        let Scope::Team { namespace } = captured.scope;
        Self {
            options: TeamStoreOptions {
                namespace,
                id: captured.binding_id,
                required: matches!(captured.requirement, Requirement::Required),
            },
            store: Some(captured.store),
        }
    }
}
impl From<TeamStoreOptions> for Binding {
    fn from(options: TeamStoreOptions) -> Self {
        Self { options, store: None }
    }
}

enum State {
    Local,
    Unloaded,
    Ready(Option<String>),
    Failed,
}
enum Pending {
    Load,
    Commit(Record),
}
pub(super) struct Journal {
    key: String,
    required: bool,
    state: State,
    pending: Option<Pending>,
    sequence: u32,
}
fn identity(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && s.trim() == s
}
impl Binding {
    pub(crate) fn destination(self, domain: &str, team: &str) -> Result<(String, bool), &'static str> {
        let TeamStoreOptions {
            namespace,
            id: binding_id,
            required,
        } = self.options;
        if self.store.is_some_and(|store| {
            store.kind != "memory-store"
                || store.api_version != 1
                || store.load != "function"
                || store.commit != "function"
        }) {
            return Err("invalid team memory store");
        }
        if !identity(&namespace, 8192) || !identity(&binding_id, 256) || !identity(team, 8192) {
            return Err("invalid team memory binding");
        }
        Ok((json!([domain, 1, namespace, team]).to_string(), required))
    }
}
impl Journal {
    pub(super) fn new(binding: Option<Binding>, team: &str) -> Result<Self, &'static str> {
        let mut journal = Self {
            key: String::new(),
            required: false,
            state: State::Local,
            pending: None,
            sequence: 0,
        };
        if let Some(binding) = binding {
            (journal.key, journal.required) = binding.destination("ai-agent-sdk-team-memory", team)?;
            journal.state = State::Unloaded;
        }
        Ok(journal)
    }
    fn issue(&mut self, pending: Pending, operation: StoreOperation) -> Result<Step, &'static str> {
        if self.pending.is_some() {
            return Err("team memory store busy");
        }
        self.sequence = self.sequence.checked_add(1).ok_or("team memory ticket overflow")?;
        self.pending = Some(pending);
        Ok(Step::Call {
            board: false,
            request: Request {
                id: self.sequence,
                operation,
            },
        })
    }
    fn failed(&mut self) -> Result<(), &'static str> {
        if self.required {
            self.state = State::Failed;
            return Err("required team memory store failed");
        }
        self.state = State::Local;
        Ok(())
    }
}

fn encode(row: &Record) -> RestoredItem {
    RestoredItem {
        id: row.id.clone(),
        kind: row.kind,
        content: json!(["team-v1", row.author, row.pinned, row.text]).to_string(),
        created_at: row.created_at.clone(),
        updated_at: row.updated_at.clone(),
    }
}

impl Memory {
    pub(crate) fn durable(&self) -> bool {
        !matches!(self.journal.state, State::Local)
    }
    pub(crate) fn load(&mut self) -> Result<Step, &'static str> {
        match self.journal.state {
            State::Unloaded => self.journal.issue(
                Pending::Load,
                StoreOperation::Load {
                    key: self.journal.key.clone(),
                    max_items: self.limits.items,
                },
            ),
            State::Failed => Err("required team memory store failed"),
            _ => Ok(Step::Ready(Value::Null)),
        }
    }
    fn restore(&mut self, snapshot: MemorySnapshot) -> Option<()> {
        let items = snapshot.into_journal()?;
        if items.len() > self.limits.items {
            return None;
        }
        let mut rows = Vec::new();
        let mut ids = std::collections::HashSet::new();
        let mut size = 0;
        for RestoredItem {
            id,
            kind,
            content,
            created_at,
            updated_at,
        } in items
        {
            let (tag, author, pinned, text): (String, String, bool, String) = serde_json::from_str(&content).ok()?;
            size += super::units(&text);
            if tag != "team-v1"
                || !valid(&text, self.limits.item)
                || size > self.limits.stored
                || !valid(&id, 128)
                || id.trim() != id
                || id.chars().any(char::is_control)
                || !ids.insert(id.clone())
                || (pinned && id.starts_with("note:"))
                || (!pinned && id != format!("note:{}", rows.len() + 1))
                || !identity(&created_at, 128)
                || !identity(&updated_at, 128)
                || !(author == "/root"
                    || author
                        .strip_prefix("/root/")
                        .is_some_and(|name| crate::team::validate_member_name(name, "author").is_ok()))
            {
                return None;
            }
            rows.push(Record {
                id,
                kind,
                text,
                author,
                pinned,
                created_at,
                updated_at,
            });
        }
        self.rows = rows;
        Some(())
    }
    pub(crate) fn note(&mut self, arguments: &str, author: &str, at: &str) -> Result<Step, &'static str> {
        let note: Note = serde_json::from_str(arguments).map_err(|_| "invalid memory_note arguments")?;
        self.write_note(note, author, at)
    }

    pub(crate) fn write_note(&mut self, note: Note, author: &str, at: &str) -> Result<Step, &'static str> {
        let row = self.prepare(note, author, at)?;
        match &self.journal.state {
            State::Local => self.publish(row).map(Step::Ready),
            State::Ready(revision) => {
                let mut items = self.rows.iter().map(encode).collect::<Vec<_>>();
                if let Some(index) = self.rows.iter().position(|r| r.id == row.id) {
                    *items.get_mut(index).ok_or("invalid team record index")? = encode(&row);
                } else {
                    items.push(encode(&row));
                }
                let input = MemoryWrite {
                    expected_revision: revision.clone(),
                    snapshot: MemorySnapshot::journal(items),
                };
                self.journal.issue(
                    Pending::Commit(row),
                    StoreOperation::Commit {
                        key: self.journal.key.clone(),
                        input,
                    },
                )
            }
            _ => Err("team memory store unavailable"),
        }
    }
    fn publish(&mut self, row: Record) -> Result<Value, &'static str> {
        let value = json!({"id":row.id,"author":row.author,"kind":row.kind,"pinned":row.pinned});
        self.apply(row);
        self.refresh()?;
        Ok(value)
    }
    pub(crate) fn settle(&mut self, id: u32, result: impl Into<Receipt>) -> Result<Value, &'static str> {
        if id != self.journal.sequence {
            return Err("stale team memory receipt");
        }
        let receipt = result.into();
        let aborted = matches!(receipt, Receipt::Failed { cancelled: true });
        match self.journal.pending.take().ok_or("unexpected team memory receipt")? {
            Pending::Load => self.loaded(receipt, aborted),
            Pending::Commit(row) => {
                if let Receipt::Committed(rev) = receipt
                    && identity(&rev, 1024)
                    && !matches!(&self.journal.state, State::Ready(Some(old)) if *old == rev)
                {
                    self.journal.state = State::Ready(Some(rev));
                } else {
                    self.journal.failed()?;
                }
                if aborted {
                    return Err("team memory write cancelled");
                }
                self.publish(row)
            }
        }
    }
    fn loaded(&mut self, receipt: Receipt, aborted: bool) -> Result<Value, &'static str> {
        match receipt {
            Receipt::Loaded(rev, snapshot) if identity(&rev, 1024) => {
                if self.restore(snapshot).is_some() {
                    self.journal.state = State::Ready(Some(rev));
                    self.refresh()?;
                } else {
                    self.journal.failed()?;
                }
            }
            Receipt::Missing => self.journal.state = State::Ready(None),
            _ if aborted => return Err("team memory load cancelled"),
            _ => self.journal.failed()?,
        }
        Ok(Value::Null)
    }
}
