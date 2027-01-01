use std::collections::{BTreeMap, BTreeSet};

/// Tracks held waits between members, including overlapping waits for the same target.
///
/// JavaScript hosts pass UTF-16 code units for exact string identity.
#[derive(Clone, Debug, Default)]
pub struct WaitGraph {
    edges: BTreeMap<Vec<u16>, BTreeMap<Vec<u16>, u64>>,
}

impl WaitGraph {
    pub(crate) fn is_empty(&self) -> bool {
        self.edges.is_empty()
    }
    /// Return whether placing another wait would create a deadlock.
    #[must_use]
    pub fn would_cycle(&self, sender: &[u16], target: &[u16]) -> bool {
        let mut pending = vec![target];
        let mut visited = BTreeSet::new();
        while let Some(current) = pending.pop() {
            if current == sender {
                return true;
            }
            if !visited.insert(current) {
                continue;
            }
            if let Some(outgoing) = self.edges.get(current) {
                pending.extend(outgoing.keys().map(Vec::as_slice));
            }
        }
        false
    }

    /// Record an edge after the host has validated the entire request.
    pub fn hold(&mut self, sender: &[u16], target: &[u16]) {
        let outgoing = self.edges.entry(sender.to_vec()).or_default();
        let count = outgoing.entry(target.to_vec()).or_default();
        *count = count.saturating_add(1);
    }

    /// End one held wait. A concurrent wait for the same target keeps its edge.
    pub fn release(&mut self, sender: &[u16], target: &[u16]) {
        let Some(outgoing) = self.edges.get_mut(sender) else {
            return;
        };
        if let Some(count) = outgoing.get_mut(target) {
            if *count > 1 {
                *count -= 1;
            } else {
                outgoing.remove(target);
            }
        }
        if outgoing.is_empty() {
            self.edges.remove(sender);
        }
    }

    /// End all held waits.
    pub fn clear(&mut self) {
        self.edges.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::WaitGraph;

    const LEAD: &[u16] = &[108, 101, 97, 100];
    const A: &[u16] = &[97];
    const B: &[u16] = &[98];

    #[test]
    fn checks_direct_and_transitive_cycles_and_clears() {
        let mut graph = WaitGraph::default();
        assert!(graph.would_cycle(LEAD, LEAD));
        assert!(!graph.would_cycle(LEAD, A));
        graph.hold(LEAD, A);
        graph.hold(A, B);
        assert!(graph.would_cycle(A, LEAD));
        assert!(graph.would_cycle(B, LEAD));
        graph.clear();
        assert!(!graph.would_cycle(B, LEAD));
        graph.release(LEAD, A);
    }

    #[test]
    fn holds_overlapping_edges_until_every_wait_is_released() {
        let mut graph = WaitGraph::default();
        graph.hold(A, B);
        graph.hold(A, B);
        graph.release(A, B);
        assert!(graph.would_cycle(B, A));
        graph.release(A, B);
        assert!(!graph.would_cycle(B, A));
    }

    #[test]
    fn distinguishes_lone_surrogates_from_replacement_characters() {
        let mut graph = WaitGraph::default();
        graph.hold(A, &[0xD800]);
        assert!(graph.would_cycle(&[0xD800], A));
        assert!(!graph.would_cycle(&[0xFFFD], A));
    }
}
