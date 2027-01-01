//! Publish child trace events into the existing bounded public stream.
use super::{Event, Fault, Frame, StreamDelivery, WireFault};
use crate::run_engine::program::{Answered, Ending};

#[derive(Clone, Copy)]
pub(in crate::run_engine) enum ProgramTrace<'a> {
    /// The parent call, the child call, the tool name, and the argument text.
    Open((&'a str, &'a str, &'a str), Option<&'a str>),
    Close((&'a str, &'a Ending)),
    /// The child waits until someone answers this request.
    Asked(&'a Event),
    Hook(&'a Event),
    Answered(&'a Answered),
}

impl StreamDelivery {
    pub(in crate::run_engine) fn program_trace(
        &self,
        transition: ProgramTrace<'_>,
        at: &str,
    ) -> Result<bool, WireFault> {
        self.with_program_trace(transition, at, |frame| {
            self.queue.append(&[frame])?;
            Ok(())
        })
        .map(|frame| frame.is_some() && self.surface == super::Surface::Agent)
    }

    pub(in crate::run_engine) fn nested_event(
        &self,
        transition: ProgramTrace<'_>,
        at: &str,
    ) -> Result<Option<crate::run_engine::agent::Event>, WireFault> {
        self.with_program_trace(transition, at, |frame| {
            Ok(super::typed::project(&frame, self.hook_message_events))
        })
    }

    fn with_program_trace<T>(
        &self,
        transition: ProgramTrace<'_>,
        at: &str,
        publish: impl FnOnce(Frame<'_>) -> Result<T, WireFault>,
    ) -> Result<Option<T>, WireFault> {
        let mut spans = self
            .spans
            .try_borrow_mut()
            .map_err(|_| WireFault::Run(Fault::HostFailure))?;
        let frame = match transition {
            ProgramTrace::Open(child, arguments) => spans.open_program(child, arguments, at)?.map(Frame::Span),
            ProgramTrace::Close(child) => spans.close_program(child, at).map(Frame::Span),
            ProgramTrace::Asked(event @ Event::ApprovalRequest { request }) => {
                let (call, _) = request.observation_identity();
                spans.program_trace(call).map(|trace| Frame::Core { event, trace })
            }
            ProgramTrace::Asked(event) | ProgramTrace::Hook(event) => Some(Frame::Untraced(event)),
            ProgramTrace::Answered(answered) => answered.event.as_ref().map(Frame::Untraced),
        };
        frame.map(publish).transpose()
    }
}
