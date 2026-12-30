//! Keep large results outside the model's request and retrieve them by locator.
mod reader;
use crate::{
    Error, StoreFuture,
    core::tool_output::spill::{Archive, Saved},
};
pub use reader::{ReadSpillTool, read_spill_tool};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::Semaphore;

#[doc(inline)]
pub use crate::core::tool_output::spill::{
    MemorySpillStoreLimits, SPILL_TOOL_NAME, SpillContext, SpillRecord, SpillSlice, preview_for_spill,
};

/// Application-owned tool output storage. A missing locator returns None.
/// All offsets and lengths count Unicode code points. Only the record size counts bytes.
pub trait SpillStore: Send + Sync {
    /// Save the full output and return the retrieval instructions for the model.
    fn save(&self, text: String, context: SpillContext) -> StoreFuture<'_, SpillRecord>;
    /// Return the selected page, or None if its entry has expired.
    fn read<'a>(&'a self, locator: &'a str, offset: u32, limit: u32) -> StoreFuture<'a, Option<SpillSlice>>;
    /// Return numbered matching lines, up to the supplied limit, using an ECMAScript pattern.
    fn search<'a>(&'a self, locator: &'a str, pattern: &'a str, limit: u32) -> StoreFuture<'a, Option<Vec<String>>>;
}

/// In-process output storage. Clones share the same archive. A restart discards it.
/// At most two searches run at once across clones. Additional searches wait for a slot.
/// Dropping a search stops it between lines. A match in progress can finish on its own
/// thread without keeping the Tokio runtime alive.
#[derive(Clone)]
pub struct MemorySpillStore {
    entries: Arc<Mutex<Archive>>,
    searches: Arc<Semaphore>,
}

impl MemorySpillStore {
    /// Create an empty store. The default limits retain 64 entries and 32 million characters.
    pub fn new(limits: MemorySpillStoreLimits) -> Result<Self, Error> {
        Ok(Self {
            entries: Arc::new(Mutex::new(Archive::new(limits)?)),
            searches: Arc::new(Semaphore::new(2)),
        })
    }
    fn archive(&self) -> Result<MutexGuard<'_, Archive>, Error> {
        self.entries.lock().map_err(|_| Error::host("spill store unavailable"))
    }
}

impl SpillStore for MemorySpillStore {
    fn save(&self, text: String, context: SpillContext) -> StoreFuture<'_, SpillRecord> {
        Box::pin(async move { self.archive()?.save(text, context) })
    }

    fn read<'a>(&'a self, locator: &'a str, offset: u32, limit: u32) -> StoreFuture<'a, Option<SpillSlice>> {
        Box::pin(async move {
            let entry = self.archive()?.get(locator);
            Ok(entry.map(|row| row.read(offset, limit)))
        })
    }

    fn search<'a>(&'a self, locator: &'a str, pattern: &'a str, limit: u32) -> StoreFuture<'a, Option<Vec<String>>> {
        Box::pin(async move {
            let entry = self.archive()?.get(locator);
            let Some(entry) = entry else { return Ok(None) };
            let permit = self
                .searches
                .clone()
                .acquire_owned()
                .await
                .map_err(|e| Error::host(e.to_string()))?;
            let pattern = pattern.to_owned();
            let (sender, receiver) = tokio::sync::oneshot::channel();
            let worker = std::thread::Builder::new()
                .name("agent-spill-search".into())
                .spawn(move || {
                    let _permit = permit;
                    let matches = search(&entry, &pattern, limit, || sender.is_closed());
                    let _ = sender.send(matches);
                })
                .map_err(|e| Error::host(e.to_string()))?;
            drop(worker);
            receiver.await.map_err(|e| Error::host(e.to_string()))?.map(Some)
        })
    }
}

fn search(entry: &Saved, pattern: &str, limit: u32, cancelled: impl Fn() -> bool) -> Result<Vec<String>, Error> {
    if cancelled() {
        return Err(Error::host("search cancelled"));
    }
    // RegExp without the Unicode flag treats both the pattern and haystack as individual UTF-16 units.
    let units = pattern.encode_utf16().map(u32::from);
    let regex = regress::Regex::from_unicode(units, regress::Flags::default())
        .map_err(|e| invalid_pattern(pattern, &e.to_string()))?;
    let mut units = Vec::new();
    entry.search(limit, |line| {
        if cancelled() {
            return Err(Error::host("search cancelled"));
        }
        units.clear();
        units.extend(line.encode_utf16());
        Ok(regex.find_from_ucs2(&units, 0).next().is_some())
    })
}

fn invalid_pattern(pattern: &str, reason: &str) -> Error {
    let message = match reason {
        "Unbalanced bracket" => "Unterminated character class",
        "Unbalanced parenthesis" if pattern.ends_with(')') => "Unmatched ')'",
        "Unbalanced parenthesis" => "Unterminated group",
        "Range values reversed, start char code is greater than end char code." => {
            "Range out of order in character class"
        }
        "Invalid atom character" | "Quantifier not allowed here" => "Nothing to repeat",
        "Invalid token at named capture group identifier" if pattern.contains("(?<") => "Invalid capture group name",
        "Invalid token at named capture group identifier" | "Invalid group modifier" => "Invalid group",
        "Invalid quantifier" => "numbers out of order in {} quantifier",
        "Incomplete escape" => r"\ at end of pattern",
        _ => reason,
    };
    Error::tool(format!("Invalid regular expression: /{pattern}/: {message}"))
}
