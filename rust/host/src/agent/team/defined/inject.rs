//! A failed or abandoned callback releases its reservation even if no future polls it again.
use super::{super::SendAgentMessageResult, Error, Shared, resident};
use crate::Cancel;
use std::sync::Arc;

struct Delivery<'a> {
    shared: &'a Shared,
    pending: Option<Box<resident::Injection>>,
}

impl Drop for Delivery<'_> {
    fn drop(&mut self) {
        if let Some(input) = self.pending.take() {
            self.shared.state().core.reject(*input);
        }
    }
}

impl Shared {
    pub(super) fn addressed(&self, name: &str) -> Option<Arc<dyn super::TeamSessionPort>> {
        let state = self.state();
        state.members.get(&state.core.sender(name).ok()?).cloned()
    }

    pub(super) async fn inject(
        self: &Arc<Self>,
        input: Box<resident::Injection>,
        cancel: Cancel,
    ) -> Result<SendAgentMessageResult, Error> {
        let mut delivery = Delivery {
            shared: self,
            pending: Some(input),
        };
        let missing = || Error::host("team delivery is not pending");
        let pending = delivery.pending.as_mut().ok_or_else(missing)?;
        let session = self.member(pending.slot())?;
        let message = super::TeamInput::Mail(pending.message()?);
        tokio::select! {
            biased;
            reason=self.stop.cancelled()=>return Err(Error::Cancelled{reason:reason.to_owned()}),
            reason=cancel.cancelled()=>return Err(Error::Cancelled{reason:reason.to_owned()}),
            result=session.inject(message)=>{result?;}
        }
        let input = delivery.pending.take().ok_or_else(missing)?;
        let (receipt, slot) = self.state().core.injected(*input, self.now())?;
        self.publish();
        self.changed.send_replace(());
        if let Some(slot) = slot {
            self.wake(slot);
        }
        Ok(receipt)
    }
}
