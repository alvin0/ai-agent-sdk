//! Per-team records. Only the coordinator can assign an author or publish a revision.
mod store;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, RwLock};
pub(crate) use store::Binding;
use store::Journal;
pub use store::TeamStoreOptions;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
/// A note's purpose and priority in the shared prompt.
pub enum Kind {
    /// What the team is trying to achieve.
    Objective,
    /// A constraint that the team must observe.
    Constraint,
    /// A choice made by the team.
    Decision,
    /// A fact gathered during the run.
    Fact,
    /// Work already done.
    Progress,
    /// A suggested next action.
    NextStep,
}

impl Kind {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Objective => "objective",
            Self::Constraint => "constraint",
            Self::Decision => "decision",
            Self::Fact => "fact",
            Self::Progress => "progress",
            Self::NextStep => "next-step",
        }
    }
}
/// A new team note. The coordinator assigns its author and timestamps.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    /// Purpose of the note.
    pub kind: Kind,
    /// Text to share.
    pub text: String,
    /// A pinned identifier. Defaults to an automatically numbered, unpinned note.
    pub id: Option<String>,
}
impl Note {
    /// Create an unpinned note.
    pub fn new(kind: Kind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            id: None,
        }
    }
    /// Assign an identifier and replace the previous note with this id, if present.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    query: Option<String>,
    kinds: Option<Vec<Kind>>,
    limit: Option<usize>,
}

/// A note with its team-assigned identity and timestamps.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    /// Stable note identity.
    pub id: String,
    /// Purpose of the note.
    pub kind: Kind,
    /// Address of the last writer.
    pub author: String,
    /// Stored text.
    pub text: String,
    /// True when the writer supplied an explicit id.
    pub pinned: bool,
    /// Time of the first write.
    pub created_at: String,
    /// Time of the latest write.
    pub updated_at: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Config {
    max_items: Option<usize>,
    max_item_chars: Option<usize>,
    max_stored_chars: Option<usize>,
    max_injected_chars: Option<usize>,
    #[serde(default)]
    seed: Vec<Note>,
    binding: Option<Binding>,
}

#[derive(Clone, Copy)]
struct Limits {
    items: usize,
    item: usize,
    stored: usize,
    injected: usize,
}

#[derive(Clone, Default)]
pub(crate) struct Summary(Arc<RwLock<Option<String>>>);
impl Summary {
    pub(crate) fn read(&self) -> Result<Option<String>, &'static str> {
        self.0.read().map(|v| v.clone()).map_err(|_| "team memory unavailable")
    }
}
pub(crate) struct Memory {
    limits: Limits,
    rows: Vec<Record>,
    pub(crate) summary: Summary,
    journal: Journal,
}
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}
fn valid(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && units(text) <= max
}
fn clip(text: &str, mut budget: usize) -> &str {
    for (i, ch) in text.char_indices() {
        let Some(left) = budget.checked_sub(ch.len_utf16()) else {
            return &text[..i];
        };
        budget = left;
    }
    text
}
impl Config {
    pub(crate) fn open(self, team: &str, at: &str) -> Result<Box<Memory>, &'static str> {
        let limits = Limits {
            items: self.max_items.unwrap_or(1024),
            item: self.max_item_chars.unwrap_or(65536),
            stored: self.max_stored_chars.unwrap_or(1048576),
            injected: self.max_injected_chars.unwrap_or(12000),
        };
        if !(1..=1024).contains(&limits.items)
            || !(1..=65536).contains(&limits.item)
            || !(1..=1048576).contains(&limits.stored)
            || !(1..=65536).contains(&limits.injected)
            || self.seed.len() > limits.items
        {
            return Err("invalid team memory limits");
        }
        let mut memory = Memory {
            limits,
            rows: vec![],
            summary: Summary::default(),
            journal: Journal::new(self.binding, team)?,
        };
        for note in self.seed {
            let row = memory.prepare(note, "/root", at)?;
            memory.apply(row);
        }
        memory.refresh()?;
        Ok(Box::new(memory))
    }
}

impl Memory {
    pub(crate) fn records(&self) -> Vec<Record> {
        self.rows.clone()
    }
    pub(crate) fn snapshot(&self) -> Value {
        json!(self.rows)
    }
    fn prepare(&self, note: Note, author: &str, at: &str) -> Result<Record, &'static str> {
        let pinned = note.id.is_some();
        let id = note.id.unwrap_or_else(|| format!("note:{}", self.rows.len() + 1));
        if !valid(&id, 128)
            || id.trim() != id
            || id.chars().any(char::is_control)
            || (pinned && id.starts_with("note:"))
            || !valid(&note.text, self.limits.item)
        {
            return Err("invalid team memory id or text (note: is reserved)");
        }
        let old = self.rows.iter().find(|row| row.id == id);
        if old.is_none() && self.rows.len() >= self.limits.items {
            return Err("team memory capacity reached");
        }
        if self
            .rows
            .iter()
            .filter(|r| r.id != id)
            .map(|r| units(&r.text))
            .sum::<usize>()
            + units(&note.text)
            > self.limits.stored
        {
            return Err("team memory character limit reached");
        }
        Ok(Record {
            id,
            kind: note.kind,
            text: note.text,
            author: author.into(),
            pinned,
            created_at: old.map_or_else(|| at.into(), |r| r.created_at.clone()),
            updated_at: at.into(),
        })
    }
    fn apply(&mut self, row: Record) {
        if let Some(previous) = self.rows.iter_mut().find(|r| r.id == row.id) {
            *previous = row;
        } else {
            self.rows.push(row);
        }
    }
    fn ranked(&self) -> Vec<&Record> {
        let mut rows = self.rows.iter().rev().collect::<Vec<_>>();
        rows.sort_by_key(|row| (!row.pinned, row.kind));
        rows
    }
    fn refresh(&self) -> Result<(), &'static str> {
        let mut budget = self.limits.injected;
        let mut out = String::new();
        for row in self.ranked() {
            let line = format!("[{} {} {}] {}\n", row.kind.label(), row.author, row.id, row.text);
            let part = clip(&line, budget);
            out.push_str(part);
            budget -= units(part);
            if part.len() != line.len() || budget == 0 {
                break;
            }
        }
        *self.summary.0.write().map_err(|_| "team memory unavailable")? = (!out.is_empty()).then_some(out);
        Ok(())
    }
    pub(crate) fn read(&self, args: &str) -> Result<Value, &'static str> {
        let Search { query, kinds, limit } = serde_json::from_str(args).map_err(|_| "invalid memory_read arguments")?;
        let limit = limit.unwrap_or(10);
        if !(1..=50).contains(&limit)
            || query.as_ref().is_some_and(|q| units(q) > 512)
            || kinds.as_ref().is_some_and(|k| k.len() > 6)
        {
            return Err("invalid memory_read limits");
        }
        let needle = query.unwrap_or_default().to_lowercase();
        let mut items = vec![];
        let mut remaining = 12000usize;
        let mut truncated = false;
        for row in self.ranked() {
            if kinds.as_ref().is_some_and(|k| !k.contains(&row.kind))
                || (!needle.is_empty()
                    && !row.text.to_lowercase().contains(&needle)
                    && !row.id.to_lowercase().contains(&needle))
            {
                continue;
            }
            if items.len() >= limit {
                truncated = true;
                break;
            }
            let mut item = json!({"id":row.id,"author":row.author,"kind":row.kind,"pinned":row.pinned,"text":""});
            let Some(available) = remaining.checked_sub(item.to_string().len() + 1) else {
                truncated = true;
                break;
            };
            let mut text = clip(&row.text, available);
            while !text.is_empty() && json!(text).to_string().len() > available + 2 {
                text = clip(text, units(text) / 2);
            }
            *item.get_mut("text").ok_or("missing text")? = json!(text);
            remaining -= item.to_string().len() + 1;
            items.push(item);
            if text.len() != row.text.len() {
                truncated = true;
                break;
            }
        }
        Ok(json!({"items":items,"truncated":truncated}))
    }
}

#[cfg(test)]
mod tests;

/// Team-wide memory limits. The team has no shared memory until these options are supplied.
#[derive(Clone, Debug, Default)]
pub struct TeamMemoryOptions {
    /// Maximum number of records. Defaults to 1,024.
    pub max_items: Option<usize>,
    /// Maximum UTF-16 units in one note. Defaults to 65,536.
    pub max_item_chars: Option<usize>,
    /// Maximum UTF-16 units across stored notes. Defaults to 1,048,576.
    pub max_stored_chars: Option<usize>,
    /// Prompt projection budget in UTF-16 units. Defaults to 12,000.
    pub max_injected_chars: Option<usize>,
    /// Lead-authored notes to apply in order. Empty by default.
    pub seed: Vec<Note>,
}
impl Config {
    pub(crate) fn resident(options: Option<TeamMemoryOptions>, store: Option<TeamStoreOptions>) -> Option<Self> {
        let Some(binding) = store else {
            return options.map(Into::into);
        };
        let mut config = Self::from(options.unwrap_or_default());
        config.binding = Some(binding.into());
        Some(config)
    }
}

impl From<TeamMemoryOptions> for Config {
    fn from(input: TeamMemoryOptions) -> Self {
        let TeamMemoryOptions {
            max_items,
            max_item_chars,
            max_stored_chars,
            max_injected_chars,
            seed,
        } = input;
        Self {
            max_items,
            max_item_chars,
            max_stored_chars,
            max_injected_chars,
            seed,
            binding: None,
        }
    }
}
