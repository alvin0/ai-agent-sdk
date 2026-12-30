//! One journal per team. Publication occurs only after a successful CAS,
//! or a transition to local-only mode under best-effort persistence.
use super::{Kind, Memory, Note, Record, valid};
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
pub(crate) struct Binding {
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
        let Binding {
            binding_id,
            requirement,
            scope: Scope::Team { namespace },
            store,
        } = self;
        if store.kind != "memory-store"
            || store.api_version != 1
            || store.load != "function"
            || store.commit != "function"
        {
            return Err("invalid team memory store");
        }
        if !identity(&namespace, 8192) || !identity(&binding_id, 256) || !identity(team, 8192) {
            return Err("invalid team memory binding");
        }
        Ok((
            json!([domain, 1, namespace, team]).to_string(),
            matches!(requirement, Requirement::Required),
        ))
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
    fn issue(&mut self, pending: Pending, mut request: Value) -> Result<Value, &'static str> {
        if self.pending.is_some() {
            return Err("team memory store busy");
        }
        self.sequence = self.sequence.checked_add(1).ok_or("team memory ticket overflow")?;
        let fields = request.as_object_mut().ok_or("invalid store request")?;
        fields.insert("id".into(), json!(self.sequence));
        fields.insert("key".into(), json!(self.key));
        self.pending = Some(pending);
        Ok(json!({"request":request}))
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u8,
    items: Vec<Item>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Item {
    id: String,
    kind: Kind,
    content: String,
    created_at: String,
    updated_at: String,
}
fn encode(row: &Record) -> Value {
    json!({"id":row.id,"kind":row.kind,"content":json!(["team-v1",row.author,row.pinned,row.text]).to_string(),
        "createdAt":row.created_at,"updatedAt":row.updated_at})
}
fn revision(result: &Value) -> Option<String> {
    result
        .get("revision")?
        .as_str()
        .filter(|r| identity(r, 1024))
        .map(str::to_owned)
}

impl Memory {
    pub(crate) fn durable(&self) -> bool {
        !matches!(self.journal.state, State::Local)
    }
    pub(crate) fn load(&mut self) -> Result<Value, &'static str> {
        match self.journal.state {
            State::Unloaded => self
                .journal
                .issue(Pending::Load, json!({"action":"load","maxItems":self.limits.items})),
            State::Failed => Err("required team memory store failed"),
            _ => Ok(Value::Null),
        }
    }
    fn restore(&mut self, value: Value) -> Option<()> {
        let Snapshot { version: 1, items } = serde_json::from_value(value).ok()? else {
            return None;
        };
        if items.len() > self.limits.items {
            return None;
        }
        let mut rows = Vec::new();
        let mut ids = std::collections::HashSet::new();
        let mut size = 0;
        for Item {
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
    pub(crate) fn note(&mut self, arguments: &str, author: &str, at: &str) -> Result<Value, &'static str> {
        let note: Note = serde_json::from_str(arguments).map_err(|_| "invalid memory_note arguments")?;
        self.write_note(note, author, at)
    }

    pub(crate) fn write_note(&mut self, note: Note, author: &str, at: &str) -> Result<Value, &'static str> {
        let row = self.prepare(note, author, at)?;
        match &self.journal.state {
            State::Local => self.publish(row),
            State::Ready(revision) => {
                let mut items = self.rows.iter().map(encode).collect::<Vec<_>>();
                if let Some(index) = self.rows.iter().position(|r| r.id == row.id) {
                    *items.get_mut(index).ok_or("invalid team record index")? = encode(&row);
                } else {
                    items.push(encode(&row));
                }
                let input = json!({"expectedRevision":revision,"snapshot":{"version":1,"items":items}});
                self.journal
                    .issue(Pending::Commit(row), json!({"action":"commit","input":input}))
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
    pub(crate) fn settle(&mut self, id: u32, mut result: Value) -> Result<Value, &'static str> {
        if id != self.journal.sequence {
            return Err("stale team memory receipt");
        }
        let status = result.get_mut("status").map(Value::take);
        let status = status.as_ref().and_then(Value::as_str);
        let aborted = result.pointer("/facts/callerAborted") == Some(&Value::Bool(true));
        match self.journal.pending.take().ok_or("unexpected team memory receipt")? {
            Pending::Load => {
                match status {
                    Some("loaded")
                        if let Some(rev) = revision(&result)
                            && result
                                .get_mut("snapshot")
                                .and_then(|v| self.restore(v.take()))
                                .is_some() =>
                    {
                        self.journal.state = State::Ready(Some(rev));
                        self.refresh()?;
                    }
                    Some("not-found") => self.journal.state = State::Ready(None),
                    _ if aborted => return Err("team memory load cancelled"),
                    _ => self.journal.failed()?,
                }
                Ok(Value::Null)
            }
            Pending::Commit(row) => {
                if status == Some("committed")
                    && let Some(rev) = revision(&result)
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
}
