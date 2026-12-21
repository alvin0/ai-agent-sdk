//! Publish child trace events into the existing bounded public stream.
use super::{Fault, Frame, StreamDelivery, WireFault};

#[derive(Clone, Copy)]
pub(in crate::run_engine) enum ProgramTrace<'a> {
    Open((&'a str, &'a str, &'a str)),
    Close((&'a str, crate::run_engine::report::Status)),
}

impl StreamDelivery {
    pub(in crate::run_engine) fn program_trace(
        &self,
        transition: ProgramTrace<'_>,
        at: &str,
    ) -> Result<bool, WireFault> {
        let mut spans = self
            .spans
            .try_borrow_mut()
            .map_err(|_| WireFault::Run(Fault::HostFailure))?;
        let event = match transition {
            ProgramTrace::Open(child) => spans.open_program(child, at)?,
            ProgramTrace::Close(child) => spans.close_program(child, at),
        };
        if let Some(event) = event {
            self.queue.append(&[Frame::Span(event)])?;
            // Inline streams drain with the next turn publication. There is no parked reader.
            return Ok(self.surface == super::Surface::Agent);
        }
        Ok(false)
    }
}
