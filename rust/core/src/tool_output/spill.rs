//! A bounded store for oversized tool output. Retention counts code points, billing counts UTF-8 bytes.
pub mod read;
use crate::run_engine::agent::Error;
use serde::Serialize;
use std::{collections::VecDeque, sync::Arc};

/// Name reserved for the retrieval tool whenever a spill store is mounted.
pub const SPILL_TOOL_NAME: &str = "read_tool_output";
pub(crate) const LOCATOR_PREFIX: &str = "spill:";
pub(crate) const INSTRUCTIONS: &str = "Call read_tool_output with locator \"";
pub(crate) const RETRIEVAL: &str = "\" to read the rest, or with a pattern to search it.";

/// Save the two ends of the text with the same omission marker as a tool result.
pub fn preview_for_spill(text: &str, max_tokens: u32) -> String {
    crate::agent_loop::output::shorten_to(text, f64::from(max_tokens)).0
}

/// Soft retention bounds. A single oversized entry remains readable until the next save.
#[derive(Clone, Copy, Debug)]
pub struct MemorySpillStoreLimits {
    /// Maximum number of entries, 64 by default.
    pub max_entries: u64,
    /// Maximum number of Unicode code points, 32 million by default.
    pub max_chars: u64,
}

impl Default for MemorySpillStoreLimits {
    fn default() -> Self {
        Self {
            max_entries: 64,
            max_chars: 32_000_000,
        }
    }
}

impl MemorySpillStoreLimits {
    pub(crate) fn check(field: &str, value: u64) -> Result<u64, String> {
        if (1..=9_007_199_254_740_991).contains(&value) {
            Ok(value)
        } else {
            Err(format!("spill store {field} must be a positive safe integer"))
        }
    }
}

/// Identity of the tool result being saved.
#[derive(Clone, Debug)]
pub struct SpillContext {
    /// Name of the tool that produced this output.
    pub tool_name: String,
    /// Model-supplied identifier for this invocation.
    pub call_id: String,
}

/// Reference returned by a successful save.
#[derive(Clone, Debug, Serialize)]
pub struct SpillRecord {
    /// Opaque lookup key used by subsequent reads.
    pub locator: String,
    /// UTF-8 size of the original text.
    pub bytes: u64,
    /// Instructions shown after the shortened output.
    pub retrieval: String,
}

/// A page measured in Unicode code points.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpillSlice {
    /// Starting position, clamped to the length of the original output.
    pub offset: u32,
    /// Size of the complete output, in code points.
    pub total_chars: u32,
    /// Selected text.
    pub text: String,
}

/// A reservation evicts the oldest records before the caller's tool name is evaluated.
pub(crate) struct Retention {
    bounds: MemorySpillStoreLimits,
    lengths: VecDeque<u32>,
    held: u64,
    next: u64,
}

impl Retention {
    pub(crate) fn new(bounds: MemorySpillStoreLimits) -> Self {
        Self {
            bounds,
            lengths: VecDeque::new(),
            held: 0,
            next: 0,
        }
    }

    pub(crate) fn reserve(&mut self, chars: u32) -> (usize, u64) {
        let mut removed = 0;
        while u64::try_from(self.lengths.len()).unwrap_or(u64::MAX) >= self.bounds.max_entries
            || self.held + u64::from(chars) > self.bounds.max_chars
        {
            let Some(length) = self.lengths.pop_front() else {
                break;
            };
            self.held -= u64::from(length);
            removed += 1;
        }
        self.next = self.next.saturating_add(1);
        (removed, self.next)
    }

    pub(crate) fn committed(&mut self, chars: u32) {
        self.lengths.push_back(chars);
        self.held += u64::from(chars);
    }
}

/// One retained entry, shared with a search while the store continues to accept writes.
#[derive(Clone)]
pub struct Saved {
    text: Arc<str>,
    chars: u32,
}

impl Saved {
    /// Select matching lines in order. The host owns regular expression evaluation.
    pub fn search<E>(&self, limit: u32, mut matches: impl FnMut(&str) -> Result<bool, E>) -> Result<Vec<String>, E> {
        select(
            self.text.split('\n'),
            f64::from(limit),
            |line| matches(line),
            |prefix, line| Ok(prefix + line),
        )
    }

    /// Read a character window. A zero limit requests one character.
    pub fn read(&self, offset: u32, limit: u32) -> SpillSlice {
        let (offset, limit) = super::spill_bounds(self.chars, offset, limit);
        let text = self
            .text
            .chars()
            .skip(usize::try_from(offset).unwrap_or(usize::MAX))
            .take(usize::try_from(limit).unwrap_or(usize::MAX))
            .collect();
        SpillSlice {
            offset,
            total_chars: self.chars,
            text,
        }
    }
}

pub(crate) fn select<T, R, E>(
    lines: impl Iterator<Item = T>,
    limit: f64,
    mut test: impl FnMut(&T) -> Result<bool, E>,
    mut number: impl FnMut(String, T) -> Result<R, E>,
) -> Result<Vec<R>, E> {
    let mut found = 0.0;
    let mut selected = Vec::new();
    for (index, line) in lines.enumerate() {
        if found >= limit || limit.is_nan() {
            break;
        }
        if test(&line)? {
            selected.push(number(format!("{}: ", index + 1), line)?);
            found += 1.0;
        }
    }
    Ok(selected)
}

/// Insertion-ordered storage. Reads never extend an entry's lifetime in the store.
pub struct Archive {
    retention: Retention,
    entries: VecDeque<(String, Saved)>,
}

impl Archive {
    /// Apply retention bounds immediately. Each must be a positive safe integer.
    pub fn new(bounds: MemorySpillStoreLimits) -> Result<Self, Error> {
        MemorySpillStoreLimits::check("maxEntries", bounds.max_entries).map_err(Error::config)?;
        MemorySpillStoreLimits::check("maxChars", bounds.max_chars).map_err(Error::config)?;
        Ok(Self {
            retention: Retention::new(bounds),
            entries: VecDeque::new(),
        })
    }

    /// Reserve room and issue the next locator in insertion order.
    pub fn save(&mut self, text: String, context: SpillContext) -> Result<SpillRecord, Error> {
        let bytes = u64::try_from(text.len()).map_err(|_| Error::tool("spill output too large"))?;
        let chars = u32::try_from(text.chars().count()).map_err(|_| Error::tool("spill output too large"))?;
        let (remove, number) = self.retention.reserve(chars);
        let locator = format!("{LOCATOR_PREFIX}{}:{number}", context.tool_name);
        self.entries.drain(..remove);
        self.entries.push_back((
            locator.clone(),
            Saved {
                text: text.into(),
                chars,
            },
        ));
        self.retention.committed(chars);
        let retrieval = format!("{INSTRUCTIONS}{locator}{RETRIEVAL}");
        Ok(SpillRecord {
            locator,
            bytes,
            retrieval,
        })
    }

    /// Return an immutable view or None after eviction.
    pub fn get(&self, locator: &str) -> Option<Saved> {
        self.entries
            .iter()
            .find(|(key, _)| key == locator)
            .map(|(_, v)| v.clone())
    }
}
