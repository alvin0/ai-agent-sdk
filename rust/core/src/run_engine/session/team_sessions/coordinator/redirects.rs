//! Route one host abort per retired activation, even if more replacement input arrives.
use super::{Generation, MemberId};
use crate::run_engine::Fault;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub(super) struct Ticket(u32);

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine::session::team_sessions) struct Cancellation {
    ticket: Ticket,
    pub(in crate::run_engine::session::team_sessions) member: MemberId,
    pub(in crate::run_engine::session::team_sessions) retiring: Generation,
}

struct Pending {
    cancellation: Cancellation,
    replacement: Generation,
}

#[derive(Default)]
pub(super) struct Redirects {
    pending: BTreeMap<MemberId, Pending>,
    next: u32,
}

impl Redirects {
    pub(super) fn check(&self, member: MemberId, generation: Generation) -> Result<(), Fault> {
        if let Some(pending) = self.pending.get(&member) {
            if generation != pending.cancellation.retiring {
                return Err(Fault::CompletionOrder);
            }
        } else if self.next == u32::MAX {
            return Err(Fault::IdExhausted);
        }
        Ok(())
    }

    pub(super) fn request(
        &mut self,
        member: MemberId,
        retiring: Generation,
        replacement: Generation,
    ) -> Result<Option<Cancellation>, Fault> {
        if replacement <= retiring {
            return Err(Fault::CompletionOrder);
        }
        if let Some(pending) = self.pending.get_mut(&member) {
            if pending.cancellation.retiring != retiring || pending.replacement >= replacement {
                return Err(Fault::CompletionOrder);
            }
            pending.replacement = replacement;
            return Ok(None);
        }
        let ticket = Ticket(self.next);
        self.next = self.next.checked_add(1).ok_or(Fault::IdExhausted)?;
        let cancellation = Cancellation {
            ticket,
            member,
            retiring,
        };
        self.pending.insert(
            member,
            Pending {
                cancellation,
                replacement,
            },
        );
        Ok(Some(cancellation))
    }

    pub(super) fn retiring(&self, member: MemberId, generation: Generation) -> bool {
        self.pending
            .get(&member)
            .is_some_and(|pending| pending.cancellation.retiring == generation)
    }

    pub(super) fn finish(&mut self, receipt: Cancellation) -> Result<Generation, Fault> {
        let pending = self.pending.get(&receipt.member).ok_or(Fault::CompletionOrder)?;
        if pending.cancellation.ticket != receipt.ticket || pending.cancellation.retiring != receipt.retiring {
            return Err(Fault::CompletionOrder);
        }
        self.pending
            .remove(&receipt.member)
            .map(|pending| pending.replacement)
            .ok_or(Fault::CompletionOrder)
    }

    pub(super) fn remove(&mut self, member: MemberId) {
        self.pending.remove(&member);
    }
}

#[cfg(test)]
mod tests {
    use super::{Fault, Generation, MemberId, Redirects};

    #[test]
    fn replacing_a_replacement_keeps_one_abort_and_one_acknowledgement() -> Result<(), Fault> {
        let mut pending = Redirects::default();
        let member = MemberId(1);
        let first = Generation::default();
        let replacement = first.checked_next().ok_or(Fault::IdExhausted)?;
        let latest = replacement.checked_next().ok_or(Fault::IdExhausted)?;
        let cancel = pending
            .request(member, first, replacement)?
            .ok_or(Fault::CompletionKind)?;
        assert!(pending.request(member, first, latest)?.is_none());
        assert!(pending.retiring(member, first));
        let mut stale = cancel;
        stale.retiring = replacement;
        assert!(matches!(pending.finish(stale), Err(Fault::CompletionOrder)));
        assert_eq!(pending.finish(cancel)?, latest);
        assert!(matches!(pending.finish(cancel), Err(Fault::CompletionOrder)));
        pending.remove(member);
        assert!(!pending.retiring(member, first));
        Ok(())
    }
}
