//! Keep the admitted children of a completed around callback alive independently.
use super::{
    EffectId, Fault,
    tool_around_wave::{Action, Reply, Wave},
    wire::{WireFault, decode, encode},
};
use serde::Serialize;
use std::collections::{BTreeMap, btree_map::Entry};

#[derive(Debug, Serialize)]
pub(super) struct Ticket {
    id: EffectId,
    actions: Vec<Action>,
    done: bool,
    #[serde(skip)]
    wave: Option<Box<Wave>>,
}

#[derive(Default)]
pub(super) struct Transfers(BTreeMap<EffectId, Detached>);

pub struct Detached(Box<Wave>);

#[derive(Serialize)]
struct Publication {
    actions: Vec<Action>,
    done: bool,
}

impl Ticket {
    pub(super) fn new(id: EffectId, wave: Box<Wave>, actions: Vec<Action>) -> Self {
        let done = !wave.pending_continuations();
        Self {
            id,
            actions,
            done,
            wave: Some(wave),
        }
    }
}

impl Transfers {
    pub(super) fn retain(&mut self, ticket: &mut Ticket) -> Result<(), WireFault> {
        let Entry::Vacant(entry) = self.0.entry(ticket.id) else {
            return Err(WireFault::Run(Fault::CompletionOrder));
        };
        let wave = ticket.wave.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        entry.insert(Detached(wave));
        Ok(())
    }

    pub(super) fn claim(&mut self, id: f64) -> Result<Detached, WireFault> {
        if !(0.0..=f64::from(u32::MAX)).contains(&id) || id.fract() != 0.0 {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "Validated integral u32 range"
        )]
        let key = EffectId(id as u32);
        self.0.remove(&key).ok_or(WireFault::Run(Fault::CompletionOrder))
    }
}

impl Detached {
    pub fn resume(&mut self, input: &str) -> Result<String, WireFault> {
        let replies: Vec<Reply> = decode(input)?;
        let actions = self.0.resume(replies).map_err(WireFault::Run)?;
        encode(&Publication {
            actions,
            done: !self.0.pending_continuations(),
        })
    }
}
