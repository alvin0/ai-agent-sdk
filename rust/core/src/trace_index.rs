use std::collections::HashMap;
use std::fmt;

/// Index span starts in arrival order without retaining host span payloads.
#[derive(Debug, Default)]
pub struct TraceIndex<K = Box<[u16]>> {
    latest: HashMap<K, u32>,
    opened: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpanLimit;

impl fmt::Display for SpanLimit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("trace has too many spans")
    }
}

impl std::error::Error for SpanLimit {}

impl TraceIndex {
    /// Return the parent row, or zero for a root. Rows are one-based.
    pub fn open(&mut self, id: &[u16], parent: Option<&[u16]>) -> Result<u32, SpanLimit> {
        self.insert(id.into())?;
        Ok(parent.map_or(0, |key| self.latest(key)))
    }

    pub fn latest(&self, id: &[u16]) -> u32 {
        self.latest.get(id).copied().unwrap_or(0)
    }
}

impl<K: Eq + std::hash::Hash> TraceIndex<K> {
    fn insert(&mut self, id: K) -> Result<(), SpanLimit> {
        let row = self.opened.checked_add(1).ok_or(SpanLimit)?;
        self.opened = row;
        self.latest.insert(id, row);
        Ok(())
    }
}

// Bindings intern host identities, including arbitrary JS values. Missing references
// do not allocate slots, and a null parent is always a root even for an untyped id.
impl TraceIndex<u32> {
    pub fn open_handle(&mut self, id: u32, parent: Option<u32>, null_parent: bool) -> Result<u32, SpanLimit> {
        self.insert(id)?;
        // Lookup follows insertion, including when a span names itself.
        Ok(if null_parent { 0 } else { self.latest_handle(parent) })
    }

    pub fn latest_handle(&self, id: Option<u32>) -> u32 {
        id.and_then(|key| self.latest.get(&key).copied()).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::TraceIndex;

    #[test]
    fn follows_arrival_order_with_duplicate_self_and_missing_edges() {
        let mut index = TraceIndex::default();
        let span = [1];
        let other = [2];
        let unknown_parent = [3];
        assert_eq!(index.open(&span, Some(&unknown_parent)), Ok(0));
        assert_eq!(index.open(&other, Some(&span)), Ok(1));
        assert_eq!(index.open(&span, Some(&span)), Ok(3));
        assert_eq!(index.latest(&span), 3);
        assert_eq!(index.latest(&other), 2);
        assert_eq!(index.latest(&unknown_parent), 0);
        assert_eq!(index.open(&unknown_parent, Some(&other)), Ok(2));
    }
}
