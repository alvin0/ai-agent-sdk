//! The session owns pinned memory. Only its rendered projection enters requests.
mod objective;
mod restore;

use super::Fault;
use crate::{
    js_json_utf16::{escape_embedded_json, from_units, text_size, units},
    memory::{MEMORY_RENDER_CLOSING, MEMORY_RENDER_PREAMBLE, MemoryCapacity, MemoryId, MemoryRenderRows},
    model::{ContentBlock, ExtraFields, Message},
    provider_http::policy::js_trim,
};
pub(super) use restore::Restored;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

pub(super) const SNAPSHOT_VERSION: u8 = crate::memory::records::prompt::VERSION;
const OBJECTIVE: &str = crate::memory::records::prompt::ORIGINAL;

use crate::team::memory::Kind;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
/// One memory edit. Use the same id to replace an existing item.
pub struct AgentMemorySeed {
    /// Missing by default. Generated when the seed is remembered.
    pub id: Option<String>,
    /// Priority and role in the pinned task message.
    pub kind: Kind,
    /// Nonempty note. Outer whitespace is trimmed when remembered.
    pub content: String,
}

pub(super) type Seed = AgentMemorySeed;

/// Pinned memory settings for a session. Limits count UTF-16 code units.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentMemoryConfig {
    /// Capture the first user objective unless seeded. Enabled by default.
    pub auto_capture_objective: bool,
    /// Maximum rendered length. Defaults to 12,000. Minimum 256.
    pub max_injected_chars: u64,
    /// Number of distinct items. Defaults to 1,024.
    pub max_items: u64,
    /// Maximum length of one note. Defaults to 65,536.
    pub max_item_chars: u64,
    /// Total retained text length. Defaults to 1,048,576.
    pub max_stored_chars: u64,
    /// Initial records in insertion order. Empty by default.
    #[serde(default)]
    pub seed: Vec<AgentMemorySeed>,
}

pub(super) type Config = AgentMemoryConfig;
mod limits;

/// One independent copy of a stored task note. Edit the memory with AgentMemory::remember.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentMemoryItem {
    /// Unique id within this memory.
    pub id: String,
    /// Role in the task prompt.
    pub kind: Kind,
    /// Stored text.
    pub content: String,
    /// UTC timestamp of the first write.
    pub created_at: String,
    /// UTC timestamp of the latest write.
    pub updated_at: String,
    #[serde(skip)]
    position: u32,
}

pub(super) type Item = AgentMemoryItem;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Snapshot<'a> {
    version: u8,
    pub(super) items: Vec<&'a Item>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    explicit_original_objective: bool,
}

#[derive(Clone, Copy)]
pub(super) struct RunPolicy {
    pub(super) auto_capture_objective: bool,
    pub(super) max_injected_chars: u64,
}

mod defaults;

impl Config {
    pub(super) fn run_policy(&self) -> RunPolicy {
        RunPolicy {
            auto_capture_objective: self.auto_capture_objective,
            max_injected_chars: self.max_injected_chars,
        }
    }
}

pub(super) struct Memory {
    config: Config,
    rows: BTreeMap<String, Item>,
    capacity: MemoryCapacity,
    next_position: u32,
    explicit_objective: bool,
}

impl Memory {
    pub(super) fn retain_next_id(&mut self, next: f64) -> Result<(), Fault> {
        let state = self.capacity.state();
        let [sequence, items, chars] = state;
        if !next.is_finite() || next < sequence {
            return Err(Fault::InvalidMemory);
        }
        self.capacity
            .restore_state(&[next, items, chars])
            .map_err(|_| Fault::InvalidMemory)
    }

    pub(super) fn new(mut config: Config, at: &str) -> Result<Self, Fault> {
        if config.max_injected_chars < 256
            || config.max_items == 0
            || config.max_item_chars == 0
            || config.max_stored_chars == 0
        {
            return Err(Fault::InvalidMemory);
        }
        let seed = std::mem::take(&mut config.seed);
        let capacity = MemoryCapacity::new(
            crate::run_engine::option_number(config.max_items),
            crate::run_engine::option_number(config.max_item_chars),
            crate::run_engine::option_number(config.max_stored_chars),
        )
        .map_err(|_| Fault::InvalidMemory)?;
        let mut memory = Self {
            config,
            rows: BTreeMap::new(),
            capacity,
            next_position: 0,
            explicit_objective: false,
        };
        for row in seed {
            memory.store(row, at, true)?;
        }
        Ok(memory)
    }

    fn store(&mut self, seed: Seed, at: &str, explicit: bool) -> Result<&Item, Fault> {
        let generated = seed.id.is_none().then(|| self.capacity.next_id());
        let id = seed.id.unwrap_or_else(|| format!("memory-{}", self.capacity.next_id()));
        if !crate::memory::records::validation::valid_id(&id) {
            return Err(Fault::InvalidMemory);
        }
        let content = js_trim(&seed.content);
        let width = text_units(content)?;
        if width == 0 {
            return Err(Fault::InvalidMemory);
        }
        let previous = self.rows.get(&id);
        let released = previous.map_or(Ok(-1.0), |row| text_units(&row.content).map(f64::from))?;
        let stored = self
            .capacity
            .check(released, f64::from(width), false)
            .map_err(|error| self.capacity_fault(error, &id))?;
        let position = if let Some(row) = previous {
            row.position
        } else {
            let position = self.next_position;
            self.next_position = position.checked_add(1).ok_or(Fault::IdExhausted)?;
            position
        };
        let record = Item {
            id: id.clone(),
            kind: seed.kind,
            content: content.to_owned(),
            created_at: previous.map_or_else(|| at.to_owned(), |row| row.created_at.clone()),
            updated_at: at.to_owned(),
            position,
        };
        let memory_id = generated.map_or(MemoryId::Explicit(&id), MemoryId::Generated);
        self.capacity
            .commit(previous.is_some(), stored, memory_id)
            .map_err(|_| Fault::InvalidMemory)?;
        if explicit && id == OBJECTIVE {
            self.explicit_objective = seed.kind == Kind::Objective;
        }
        let row = self.rows.entry(id).insert_entry(record);
        Ok(row.into_mut())
    }

    fn capacity_fault(&self, error: crate::memory::MemoryCapacityError, id: &str) -> Fault {
        let limits = serde_json::json!({
            "maxItems":self.config.max_items, "maxItemChars":self.config.max_item_chars,
            "maxStoredChars":self.config.max_stored_chars
        });
        let result = crate::memory::records::validation::capacity(error.code(), &limits, &id.into(), false);
        match result {
            Err(error) => Fault::MemoryCapacity { message: error.message },
            Ok(()) => Fault::InvalidMemory,
        }
    }

    pub(super) fn remember(&mut self, seed: Seed, at: &str) -> Result<&Item, Fault> {
        self.store(seed, at, true)
    }

    pub(super) fn forget(&mut self, id: &str) -> Result<bool, Fault> {
        let Some(row) = self.rows.get(id) else { return Ok(false) };
        self.capacity
            .forget(f64::from(text_units(&row.content)?))
            .map_err(|_| Fault::InvalidMemory)?;
        self.rows.remove(id);
        if id == OBJECTIVE {
            self.explicit_objective = false;
        }
        Ok(true)
    }

    pub(super) fn snapshot(&self) -> Snapshot<'_> {
        let mut items = self.rows.values().collect::<Vec<_>>();
        items.sort_by_key(|item| item.position);
        Snapshot {
            version: SNAPSHOT_VERSION,
            items,
            explicit_original_objective: self.explicit_objective,
        }
    }

    pub(super) fn render_message(&self, id: String, max_injected_chars: u64) -> Result<Option<Message>, Fault> {
        if self.rows.is_empty() {
            return Ok(None);
        }
        let text = self.render(crate::run_engine::option_number(max_injected_chars))?;
        Ok(Self::prompt(id, text))
    }

    pub(super) fn prompt(id: String, text: String) -> Option<Message> {
        let producer = crate::memory::records::prompt::producer(text.is_empty())?;
        Some(Message {
            role: "user".into(),
            content: vec![ContentBlock {
                kind: "text".into(),
                fields: ExtraFields::from_iter([("text".into(), json!(text))]),
            }],
            extra: ExtraFields::from_iter([
                ("id".into(), json!(id)),
                ("source".into(), json!({"kind":"app", "producer":producer})),
            ]),
        })
    }

    pub(super) fn render(&self, max_chars: f64) -> Result<String, Fault> {
        crate::memory::config::check_injected(max_chars, "render maxChars").map_err(|_| Fault::InvalidMemory)?;
        if self.rows.is_empty() {
            return Ok(String::new());
        }
        let mut rows = self.rows.values().collect::<Vec<_>>();
        rows.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.position.cmp(&b.position))
        });
        let mut layout = Vec::with_capacity(rows.len().saturating_mul(2));
        for row in &rows {
            let kind = row.kind.label();
            layout.extend(MemoryRenderRows::row(
                Some(kind),
                f64::from(text_units(kind)?),
                f64::from(text_units(&row.id)?),
            ));
        }
        let available = max_chars
            - f64::from(text_units(MEMORY_RENDER_PREAMBLE)?)
            - f64::from(text_units(MEMORY_RENDER_CLOSING)?)
            - 2.0;
        let plan = MemoryRenderRows::from_layout(available, &layout).map_err(|_| Fault::InvalidMemory)?;
        let mut escaped = BTreeMap::new();
        let windows = plan.fit::<Fault>(|index| {
            let item = rows
                .get(usize::try_from(index).map_err(|_| Fault::InvalidMemory)?)
                .ok_or(Fault::InvalidMemory)?;
            let text = serde_json::to_string(&item.content)
                .map(escape_embedded_json)
                .map_err(|_| Fault::InvalidMemory)?;
            let width = text_units(&text)?;
            escaped.insert(index, text);
            Ok(width)
        })?;
        let mut rendered = String::from(MEMORY_RENDER_PREAMBLE);
        for &[row, head, tail, kind] in windows.as_chunks::<4>().0 {
            let position = index(row)?;
            let item = rows
                .get(usize::try_from(position).map_err(|_| Fault::InvalidMemory)?)
                .ok_or(Fault::InvalidMemory)?;
            let content = escaped.remove(&position).ok_or(Fault::InvalidMemory)?;
            let prefix = format!("\n- {} [{}]: ", item.kind.label(), item.id);
            rendered.push_str(&prefix);
            rendered.push_str(&window(content, [head, tail, kind])?);
        }
        rendered.push('\n');
        rendered.push_str(MEMORY_RENDER_CLOSING);
        Ok(rendered)
    }
}

fn text_units(value: &str) -> Result<u32, Fault> {
    u32::try_from(text_size(value).0).map_err(|_| Fault::InvalidMemory)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Finite u32 range and integer checked"
)]
fn index(value: f64) -> Result<u32, Fault> {
    if (0.0..=f64::from(u32::MAX)).contains(&value) && value.fract() == 0.0 {
        Ok(value as u32)
    } else {
        Err(Fault::InvalidMemory)
    }
}

fn window(content: String, [head, tail, kind]: [f64; 3]) -> Result<String, Fault> {
    if kind == 0.0 {
        return Ok(content);
    }
    let units = units(&content);
    let head = usize::try_from(index(head)?).map_err(|_| Fault::InvalidMemory)?;
    let start = units.get(..head).ok_or(Fault::InvalidMemory)?;
    if kind == 1.0 {
        return Ok(from_units(start.iter().copied()));
    }
    let tail = usize::try_from(index(tail)?).map_err(|_| Fault::InvalidMemory)?;
    let end = units
        .get(units.len().saturating_sub(tail)..)
        .ok_or(Fault::InvalidMemory)?;
    Ok(from_units(start.iter().copied()) + "…" + &from_units(end.iter().copied()))
}

#[cfg(test)]
mod tests {
    use super::Memory;
    use crate::model::Message;
    use serde_json::{Value, json};

    #[test]
    fn captures_only_the_first_objective_and_renders_it_before_seed_facts() -> Result<(), Box<dyn std::error::Error>> {
        let config = serde_json::from_value(json!({
            "autoCaptureObjective": true, "maxInjectedChars": 12000, "maxItems": 4,
            "maxItemChars": 65536, "maxStoredChars": 1048576,
            "seed": [{"id":"record", "kind":"fact", "content":"Source checked."}],
        }))?;
        let at = "2026-12-10T00:00:00.000Z";
        let mut memory = Memory::new(config, at)?;
        for text in ["Inspect the first report.", "Now inspect the second."] {
            let message = serde_json::from_value::<Message>(json!({
                "role":"user", "content":[{"type":"text","text":text}],
            }))?;
            memory.capture_objective(&message, at)?;
        }
        let message = memory
            .render_message("memory".into(), 12_000)?
            .ok_or("expected the pinned message")?;
        let content = message
            .content
            .first()
            .and_then(|block| block.fields.get("text"))
            .and_then(Value::as_str)
            .ok_or("expected rendered text")?;
        let rows = content
            .lines()
            .filter(|line| line.starts_with("- "))
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            [
                "- objective [original-objective]: \"Inspect the first report.\"",
                "- fact [record]: \"Source checked.\"",
            ]
        );
        Ok(())
    }
}
