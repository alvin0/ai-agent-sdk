//! Reservation spans the application's injection only. No user code runs under the roster lock.
use super::{
    super::{ManagedFault, resident::SendAgentMessageResult},
    Connected, Delivery, Error, Moment, mailbox,
};
use crate::model::Message;

/// An addressed input awaiting the destination session's receipt.
pub struct Injection {
    slot: u32,
    delivery: Delivery,
    staged: mailbox::Staged,
}

impl Injection {
    pub(super) fn reserve(
        owner: &mut Connected,
        slot: u32,
        delivery: Delivery,
        frame: mailbox::Prepared,
    ) -> Result<Box<Self>, Error> {
        let staged = owner.mailbox.begin(frame).map_err(ManagedFault::from)?;
        Ok(Box::new(Self { slot, delivery, staged }))
    }

    /// The stable destination slot, independent of later reuse of its name.
    pub fn slot(&self) -> u32 {
        self.slot
    }

    /// Transfer this message exactly once, with the original sender and delivery metadata.
    pub fn message(&mut self) -> Result<Message, Error> {
        self.staged
            .take_message()
            .ok_or_else(|| Error::host("team message already injected"))
    }
}

impl Connected {
    /// Transfer mail to an SDK session's inbox. It will be delivered before the next model or tool effect.
    pub fn enqueue(&mut self, slot: u32, message: Message) -> Result<u32, Error> {
        self.active()?;
        let member = self.member(slot)?;
        member.input.push_back(message);
        Ok(u32::try_from(member.input.len()).unwrap_or(u32::MAX))
    }

    /// Abandon a failed or dropped injection. The message never appears in the public history.
    pub fn reject(&mut self, input: Injection) {
        self.mailbox.release(&input.staged);
    }

    /// Commit after injection, returning a wake only for the first outstanding request.
    pub fn injected(&mut self, input: Injection, now: Moment) -> Result<(SendAgentMessageResult, Option<u32>), Error> {
        self.mailbox.release(&input.staged);
        self.active()?;
        let slot = input.slot;
        self.local(slot)?;
        let accepted = self.mailbox.accept(input.staged).map_err(ManagedFault::from)?;
        self.timeline.message_accepted(accepted.clone());
        let receipt = accepted.owned_receipt().into();
        let limit = self.limits.operation_timeout_ms;
        let wake = input.delivery == Delivery::Wakeup && self.member(slot)?.request(&now, limit);
        Ok((receipt, wake.then_some(slot)))
    }

    /// Accepted mail that has not yet reached the session.
    pub fn has_mail(&self, slot: u32) -> Result<bool, Error> {
        Ok(!self.local(slot)?.input.is_empty())
    }

    /// A message queued during completion has not yet reached the session.
    pub fn unanswered(&self, slot: u32, session: &super::Session) -> Result<bool, Error> {
        Ok(self.has_mail(slot)? || session.state.has_unanswered_input())
    }
}
