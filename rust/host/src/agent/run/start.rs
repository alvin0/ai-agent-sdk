//! Open a run against the history of this conversation.
use super::{Cancel, Error, Response, Run, Session};
impl Session {
    /// Append a pending message. Text defaults to user provenance. Returns the history entry count.
    /// Pass [crate::UserInput::Pending] to [Self::run] to answer without appending another message.
    pub fn inject(&mut self, input: impl Into<crate::UserMessage>) -> Result<u32, Error> {
        self.state.inject_with(input.into(), || self.resources.identity::<16>())
    }

    /// Run to completion. Dropping the future interrupts active work.
    pub async fn run(&mut self, input: impl Into<crate::UserInput>) -> Result<Response, Error> {
        self.invoke(input).finish().await
    }

    /// Prepare a lazy invocation without collecting events. Obtain a handle before awaiting [Run::finish].
    pub fn invoke(&mut self, input: impl Into<crate::UserInput>) -> Run<'_> {
        Run::new(self, input.into(), false)
    }

    /// Run to completion or until the supplied signal is cancelled.
    pub async fn run_with_cancel(
        &mut self,
        input: impl Into<crate::UserInput>,
        cancel: Cancel,
    ) -> Result<Response, Error> {
        Run::new(self, input.into(), false).with_cancel(cancel).finish().await
    }

    /// Start a lazy event reader. Dropping it interrupts the run.
    pub fn stream(&mut self, input: impl Into<crate::UserInput>) -> Run<'_> {
        Run::new(self, input.into(), true)
    }
}
