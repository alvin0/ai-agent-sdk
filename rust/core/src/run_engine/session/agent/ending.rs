//! Close the old lifecycle separately from the next generation so dropped futures cannot leak work.
use super::{Error, HookBatch, Moment, RequestTemplate, Session};
use crate::run_engine::{Completion, lifecycle_hooks::session::End};

/// Receipt sink for a single generation. It cannot affect a session opened by a subsequent reset.
pub struct Ending(pub(in crate::run_engine::session) Box<super::super::lifecycle::Host>);

impl Ending {
    /// Check the final wave against the registrations of the generation that just ended.
    pub fn complete(mut self, answer: Completion) -> Result<(), Error> {
        Ok(self.0.finish_shutdown(answer)?)
    }
}

impl Session {
    pub(in crate::run_engine::session) fn lifecycle_id(&self) -> &str {
        self.session_id.as_deref().unwrap_or(&self.agent_id)
    }

    /// Check for closure before invoking random sources, allocating a runtime permit or notifying observers.
    pub fn require_open(&self) -> Result<(), Error> {
        crate::agent_definition::session_options::require_open(self.closed).map_err(|err| Error::host(err.message))
    }

    pub(in crate::run_engine::session) fn check_open(&self) -> Result<(), Error> {
        self.require_open()?;
        Ok(self.state.check_admission()?)
    }

    fn end_generation(&mut self, reason: End) -> Result<Option<(HookBatch, Ending)>, Error> {
        self.check_open()?;
        let id = self.lifecycle_id().to_owned();
        let batch = self.state.shutdown(reason, id)?;
        self.closed = true;
        Ok(batch.zip(self.state.lifecycle.take().map(Ending)))
    }

    /// Seal the conversation. There is at most one SessionEnd wave, even after a dropped close.
    pub fn close(&mut self) -> Result<Option<(HookBatch, Ending)>, Error> {
        if self.closed {
            return Ok(None);
        }
        self.end_generation(End::Close)
    }

    /// Clear history and task memory, retain the store binding, and draw a fresh conversation identity.
    pub fn reset(
        &mut self,
        template: &mut RequestTemplate,
        now: Moment,
        random: &dyn super::Random,
    ) -> Result<Option<(HookBatch, Ending)>, Error> {
        self.check_open()?;
        let mut fresh = Self::open(&template.definition, now)?;
        fresh.ensure_identity(random)?;
        let pending = self.end_generation(End::Reset)?;
        template.session_id.clone_from(&fresh.session_id);
        fresh.state.memory_binding = self.state.memory_binding.take();
        *self = fresh;
        Ok(pending)
    }
}
