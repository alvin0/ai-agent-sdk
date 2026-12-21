//! Cede sequencing to an active provider effect and reclaim it at a receipt boundary.
use crate::observation::MAX_SAFE_INTEGER;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(in crate::run_engine) struct Cursor(u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(in crate::run_engine) struct LeaseId(u32);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct Lease {
    pub(super) id: LeaseId,
    pub(super) next_sequence: Cursor,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct LeaseReceipt {
    pub(super) id: LeaseId,
    pub(super) next_sequence: Cursor,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::run_engine) enum Fault {
    Pending,
    MissingLease,
    StaleLease,
    InvalidSequence,
    Exhausted,
}

pub(in crate::run_engine) struct Sequence {
    next: Cursor,
    lease: Option<Lease>,
    next_lease: u32,
}

impl Default for Sequence {
    fn default() -> Self {
        Self {
            next: Cursor(1),
            lease: None,
            next_lease: 0,
        }
    }
}

impl Sequence {
    pub(super) fn observation(&mut self, run_id: &str) -> Result<(String, Cursor), Fault> {
        if self.lease.is_some() {
            return Err(Fault::Pending);
        }
        let next = self.next;
        if next.0 > MAX_SAFE_INTEGER {
            return Err(Fault::Exhausted);
        }
        self.next = Cursor(next.0 + 1);
        let id = event_id(run_id, next);
        Ok((id, next))
    }

    pub(super) fn lend(&mut self) -> Result<Lease, Fault> {
        if self.lease.is_some() {
            return Err(Fault::Pending);
        }
        let lease = Lease {
            id: LeaseId(self.next_lease),
            next_sequence: self.next,
        };
        self.next_lease = self.next_lease.checked_add(1).ok_or(Fault::Exhausted)?;
        self.lease = Some(lease);
        Ok(lease)
    }

    pub(super) fn receive(&mut self, reply: LeaseReceipt) -> Result<(), Fault> {
        let lease = self.lease.ok_or(Fault::MissingLease)?;
        if reply.id != lease.id {
            return Err(Fault::StaleLease);
        }
        if !(lease.next_sequence.0..=MAX_SAFE_INTEGER + 1).contains(&reply.next_sequence.0) {
            return Err(Fault::InvalidSequence);
        }
        self.next = reply.next_sequence;
        self.lease = None;
        Ok(())
    }
}

fn event_id(run_id: &str, sequence: Cursor) -> String {
    use std::fmt::Write as _;

    let digest = Sha256::new()
        .chain_update(b"agent-sdk observation event\0")
        .chain_update(run_id.as_bytes())
        .chain_update(sequence.0.to_be_bytes())
        .finalize();
    let mut id = String::with_capacity(32);
    for byte in digest.iter().take(16) {
        let _ = write!(id, "{byte:02x}");
    }
    id
}

#[cfg(test)]
mod tests {
    use super::{Cursor, Fault, LeaseReceipt, Sequence};

    #[test]
    fn an_invalid_lease_receipt_does_not_reopen_the_run_sequence() -> Result<(), Fault> {
        let mut sequence = Sequence::default();
        let (before, first) = sequence.observation("run")?;
        let lease = sequence.lend()?;
        assert_eq!(first, Cursor(1));
        assert_eq!(lease.next_sequence, Cursor(2));
        assert_eq!(sequence.observation("run"), Err(Fault::Pending));
        assert_eq!(
            sequence.receive(LeaseReceipt {
                id: lease.id,
                next_sequence: Cursor(1)
            }),
            Err(Fault::InvalidSequence)
        );
        assert_eq!(sequence.observation("run"), Err(Fault::Pending));
        sequence.receive(LeaseReceipt {
            id: lease.id,
            next_sequence: Cursor(14),
        })?;
        let (after, next) = sequence.observation("run")?;
        assert_eq!(next, Cursor(14));
        assert_ne!(before, after);
        assert_eq!(after.len(), 32);
        assert!(
            after
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        );
        assert_eq!(
            sequence.receive(LeaseReceipt {
                id: lease.id,
                next_sequence: Cursor(15)
            }),
            Err(Fault::MissingLease)
        );
        Ok(())
    }
}
