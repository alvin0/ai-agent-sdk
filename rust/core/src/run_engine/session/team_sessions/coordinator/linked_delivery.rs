//! Keep receipts, queue order, and mailbox reservations in the owned coordinator.
use super::hosted_peers::PeerId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub(super) struct SendId(NonZeroU32);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fault {
    Exhausted,
    PendingLimit,
    OutOfOrder,
}

struct Pending<T> {
    peer: PeerId,
    value: T,
}

pub(super) struct Sends<T> {
    last: u32,
    pending: BTreeMap<SendId, Pending<T>>,
    by_peer: BTreeMap<PeerId, BTreeSet<SendId>>,
}

impl<T> Default for Sends<T> {
    fn default() -> Self {
        Self {
            last: 0,
            pending: BTreeMap::new(),
            by_peer: BTreeMap::new(),
        }
    }
}

impl<T> Sends<T> {
    pub(super) fn authorize(&self, peer: PeerId, maximum: usize) -> Result<SendId, Fault> {
        if !crate::team::linked::admits(self.by_peer.get(&peer).map_or(0, BTreeSet::len), maximum) {
            return Err(Fault::PendingLimit);
        }
        self.last
            .checked_add(1)
            .and_then(NonZeroU32::new)
            .map(SendId)
            .ok_or(Fault::Exhausted)
    }

    pub(super) fn submit(&mut self, peer: PeerId, id: SendId, value: T) -> bool {
        // Both authorization and submission execute synchronously in a single Rust operation.
        self.last = id.0.get();
        let queue = self.by_peer.entry(peer).or_default();
        let ready = queue.is_empty();
        queue.insert(id);
        self.pending.insert(id, Pending { peer, value });
        ready
    }

    pub(super) fn active(&self, peer: PeerId) -> Option<(SendId, &T)> {
        let id = *self.by_peer.get(&peer)?.first()?;
        Some((id, &self.pending.get(&id)?.value))
    }

    pub(super) fn complete(&mut self, peer: PeerId, id: SendId) -> Result<Option<T>, Fault> {
        let Some(send) = self.pending.get(&id) else {
            // A cancelled send may still settle asynchronously in the user transport.
            return Ok(None);
        };
        if send.peer != peer || self.active(peer).is_none_or(|(active, _)| active != id) {
            return Err(Fault::OutOfOrder);
        }
        Ok(self.cancel(peer, id))
    }

    pub(super) fn cancel(&mut self, peer: PeerId, id: SendId) -> Option<T> {
        self.pending.get(&id).filter(|entry| entry.peer == peer)?;
        let queue = self.by_peer.get_mut(&peer)?;
        queue.remove(&id);
        if queue.is_empty() {
            self.by_peer.remove(&peer);
        }
        Some(self.pending.remove(&id)?.value)
    }

    pub(super) fn detach(&mut self, peer: PeerId) -> impl Iterator<Item = (SendId, T)> + '_ {
        self.by_peer
            .remove(&peer)
            .into_iter()
            .flatten()
            .filter_map(|id| self.pending.remove(&id).map(|entry| (id, entry.value)))
    }
}

#[cfg(test)]
mod tests {
    use super::{Fault, Sends};
    use crate::run_engine::session::team_sessions::coordinator::hosted_peers::{HostedPeers, Kind, Metadata, Remote};
    use serde_json::json;

    #[test]
    fn each_address_has_independent_fifo_and_unlink_retires_its_receipts() -> Result<(), Box<dyn std::error::Error>> {
        let mut peers = HostedPeers::default();
        let mut admit = |name: &str| -> Result<_, Box<dyn std::error::Error>> {
            let metadata = serde_json::from_value::<Metadata>(json!({"name":name,"agentId":"offline"}))?;
            let remote = serde_json::from_value::<Remote>(json!({"protocol":"fixture"}))?;
            peers
                .admit((metadata, Kind::Remote(remote)), (false, 0, 4, 128))
                .map_err(|error| format!("unexpected peer rejection: {error:?}").into())
        };
        let first = admit("first")?;
        let second = admit("second")?;
        let mut queue = Sends::default();
        let mut next = |peer, value| -> Result<_, Box<dyn std::error::Error>> {
            let id = queue
                .authorize(peer, 2)
                .map_err(|error| format!("unexpected send rejection: {error:?}"))?;
            Ok((id, queue.submit(peer, id, value)))
        };
        let (a, first_ready) = next(first, "a")?;
        let (b, second_ready) = next(first, "b")?;
        let (c, other_ready) = next(second, "c")?;
        assert!(first_ready && !second_ready && other_ready);
        assert_eq!(queue.authorize(first, 2), Err(Fault::PendingLimit));
        assert_eq!(queue.active(first), Some((a, &"a")));
        assert_eq!(queue.complete(first, b), Err(Fault::OutOfOrder));
        assert_eq!(queue.active(second), Some((c, &"c")));
        assert_eq!(queue.complete(first, a), Ok(Some("a")));
        assert_eq!(queue.active(first), Some((b, &"b")));
        assert_eq!(queue.detach(first).collect::<Vec<_>>(), vec![(b, "b")]);
        assert_eq!(queue.complete(first, b), Ok(None));
        assert_eq!(queue.complete(second, c), Ok(Some("c")));
        Ok(())
    }
}
