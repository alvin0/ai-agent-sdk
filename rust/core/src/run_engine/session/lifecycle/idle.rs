//! What a session keeps of its lifecycle hooks between two runs.
use super::{Fault, JsonSession, WireFault};

impl JsonSession {
    pub(in crate::run_engine::session) fn retain_lifecycle_work(
        &mut self,
        run: Option<Box<crate::run_engine::lifecycle_hooks::work::Run>>,
    ) {
        if let Some((host, run)) = self.lifecycle.as_mut().zip(run) {
            host.inspected = run.inspected;
            host.inbox = run.inbox;
            host.begun = run.begun;
            if let Some(reason) = run.closed {
                // The run told the hooks. The next run starts the session again.
                drop(host.state.end(reason));
            }
        }
    }

    pub(in crate::run_engine::session) fn check_lifecycle_idle(&self) -> Result<(), WireFault> {
        if self.admitting() || self.unheard() {
            return Err(WireFault::Run(Fault::AlreadyStarted));
        }
        if self.lifecycle.as_ref().is_some_and(|host| host.terminated) {
            return Err(WireFault::Run(Fault::Finished));
        }
        Ok(())
    }
}

impl super::Host {
    pub(in crate::run_engine::session) fn start_work(
        &mut self,
        identity: (&str, &str),
    ) -> Box<crate::run_engine::lifecycle_hooks::work::Run> {
        let mut work = Box::new(crate::run_engine::lifecycle_hooks::work::Run::new(
            std::sync::Arc::clone(&self.registry),
            std::mem::take(&mut self.inspected),
            std::mem::take(&mut self.inbox),
            identity,
        ));
        work.worker.clone_from(&self.worker);
        work.once = self.once;
        work
    }
}
