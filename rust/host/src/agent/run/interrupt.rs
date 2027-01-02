//! Interrupt a run once. Synchronous drop never starts an asynchronous operation.
use super::{Run, Work, agent};

impl Run<'_> {
    pub(super) fn interrupt(&mut self, reason: String, prepare: bool) {
        if !std::mem::take(&mut self.active) {
            return;
        }
        self.skills = None;

        if let Some(scope) = self.caller.as_mut() {
            scope.interrupt(&crate::Error::Cancelled { reason: reason.clone() });
        }
        self.signals.local.cancel(reason.clone());
        self.work.close_stream(&reason);
        let now = self.host.clock.now();
        let stopped = match self.work.summary.take() {
            Some(summary) => summary.stop(self.state.maintenance(), &reason),
            None => self.work.stopped(),
        };
        let mut stopped = match self.settlement.take() {
            Some(pending) => self.state.stop_accounting(now, reason.clone(), pending),
            None => self.state.stop(now, reason.clone(), stopped),
        };
        while let Ok(mut packet) = stopped {
            self.events.extend(packet.events);
            let Some(effect) = packet.effects.pop() else { break };
            if !matches!(effect, crate::core::run_engine::Effect::PrepareTool { .. }) {
                break;
            }
            // Only synchronous classifications remain. A dropped reader cannot call user code.
            let mut replies = Vec::new();
            let local = self.signals.local.clone();
            let at = self.host.clock.now();
            stopped = if prepare
                && self
                    .work
                    .tools
                    .dispatch(self.host, effect, (local, &mut replies))
                    .is_ok()
            {
                self.state.resume(agent::Receipts {
                    at,
                    replies,
                    model: None,
                    estimate: None,
                })
            } else {
                self.state.stop(at, reason.clone(), (None, false))
            };
        }
        self.work = Work::default();
        self.program = None;
    }
}

impl Drop for Run<'_> {
    fn drop(&mut self) {
        if self.active {
            self.interrupt("run dropped".into(), false);
        }
        self.settle();
    }
}
