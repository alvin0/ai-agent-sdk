//! A consumer may suspend an accounting callback across calls to next.
use super::{Error, Packet, Resources, Run, agent};
use crate::{RunAccountingPort, SessionBuilder};
use std::sync::Arc;

impl SessionBuilder {
    /// Register caller-owned accounting. Omit this to keep all accounting inside the session.
    /// Finalization remains with the caller, which may share a ledger across turns.
    pub fn accounting(self, port: impl RunAccountingPort) -> Self {
        self.shared_accounting(Arc::new(port))
    }

    /// Share one accounting port across sessions. Each run tracks its own outstanding operations.
    pub fn shared_accounting(mut self, port: Arc<dyn RunAccountingPort>) -> Self {
        self.accounting = Some(port);
        self
    }
}

impl Resources {
    pub(in crate::agent) fn configure_account(&self, request: &mut crate::ModelRequest) {
        if let Some(port) = self.accounting.as_ref() {
            agent::CallerOperations::configure(port.as_ref(), request);
        }
    }
}

impl Run<'_> {
    pub(super) fn interrupt_account(&mut self, error: &Error) {
        if let Some(scope) = self.caller.as_mut() {
            scope.interrupt(error);
        }
    }

    pub(super) async fn settle_call(&mut self) -> Result<Packet, Error> {
        let missing = || Error::host("missing accounting callback");
        let port = self.host.accounting.as_deref().ok_or_else(missing)?;
        let pending = self.settlement.as_mut().ok_or_else(missing)?;
        let decision = tokio::select! {
            biased;
            error=self.signals.interrupted()=>return Err(error),
            reply=pending.wait()=>reply?,
        };
        self.host.handlers.deliver_hooks(self.state)?;
        self.state
            .accounted(self.settlement.take().ok_or_else(missing)?, decision, port)
    }
}
