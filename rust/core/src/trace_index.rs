use std::collections::HashMap;
use std::fmt;

/// Index span starts in arrival order without retaining host span payloads.
#[derive(Debug, Default)]
pub struct TraceIndex {
    latest: HashMap<Box<[u16]>, u32>,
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
        let row = self.opened.checked_add(1).ok_or(SpanLimit)?;
        self.opened = row;
        self.latest.insert(id.into(), row);
        // Lookup follows insertion, including when a span names itself.
        Ok(parent.map_or(0, |key| self.latest(key)))
    }

    /// Return the latest start for the id, or zero if no start has arrived.
    pub fn latest(&self, id: &[u16]) -> u32 {
        self.latest.get(id).copied().unwrap_or(0)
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
