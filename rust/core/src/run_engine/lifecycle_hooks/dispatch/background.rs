//! A direct call can accept the completed background work of an earlier call in its scope.
//! The enclosing session owns those tasks. The receiving registry owns its own receipt counts.
use super::{Background, Fault, HookId, Registry};
use crate::run_engine::lifecycle_hooks::{admission::Delivery, resolve};

impl Registry {
    pub(super) fn remember(&self, ids: &[HookId]) -> Result<(), Fault> {
        if ids.is_empty() {
            return Ok(());
        }
        let mut counts = self.pending.lock().map_err(|_| Fault::InvalidReceipt)?;
        for id in ids {
            let count = counts.entry(*id).or_default();
            *count = count.checked_add(1).ok_or(Fault::InvalidReceipt)?;
        }
        Ok(())
    }

    pub(in crate::run_engine) fn transfer(&self, batch: &Background) -> Result<(), Fault> {
        let ids = batch
            .0
            .iter()
            .map(|receipt| {
                let index = usize::try_from(receipt.id.0).map_err(|_| Fault::UnknownReceipt)?;
                let registered = self.registrations.get(index).ok_or(Fault::UnknownReceipt)?;
                if !registered.background {
                    return Err(Fault::UnknownReceipt);
                }
                Ok(receipt.id)
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.remember(&ids)
    }
}
impl Registry {
    pub(in crate::run_engine) fn import(self, batch: Background, delivery: &mut Delivery) -> Result<(), Fault> {
        self.transfer(&batch)?;
        self.deliver(batch, delivery)
    }

    pub(in crate::run_engine::lifecycle_hooks) fn deliver(
        &self,
        batch: Background,
        delivery: &mut Delivery,
    ) -> Result<(), Fault> {
        if batch.0.is_empty() {
            return Ok(());
        }
        let mut counts = self.pending.lock().map_err(|_| Fault::InvalidReceipt)?;
        for receipt in batch.0 {
            let id = receipt.id;
            let count = counts.get_mut(&id).ok_or(Fault::UnknownReceipt)?;
            *count = count.checked_sub(1).ok_or(Fault::UnknownReceipt)?;
            let index = usize::try_from(id.0).map_err(|_| Fault::UnknownReceipt)?;
            let event = self.registrations.get(index).ok_or(Fault::UnknownReceipt)?.event;
            let output =
                resolve(event, &self.registrations, &[id], vec![receipt]).map_err(|_| Fault::InvalidReceipt)?;
            delivery.append(event, output);
        }
        Ok(())
    }
}
