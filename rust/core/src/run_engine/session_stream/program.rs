//! Publish child trace events into the existing bounded public stream.
use super::{Event, Fault, Frame, StreamDelivery, WireFault};
use crate::run_engine::{program::Ending, report::Status, tool_policy::ApprovalRequest};

#[derive(Clone, Copy)]
pub(in crate::run_engine) enum ProgramTrace<'a> {
    /// The parent call, the child call, the tool name, and the argument text.
    Open((&'a str, &'a str, &'a str), Option<&'a str>),
    Close((&'a str, &'a Ending)),
    /// The child waits until someone answers this request.
    Asked(&'a ApprovalRequest),
    Answered(Status),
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
        let event;
        let frame = match transition {
            ProgramTrace::Open(child, arguments) => spans.open_program(child, arguments, at)?.map(Frame::Span),
            ProgramTrace::Close(child) => spans.close_program(child, at).map(Frame::Span),
            ProgramTrace::Asked(request) => {
                event = Event::ApprovalRequest {
                    request: Box::new(request.clone()),
                };
                let (call, _) = request.observation_identity();
                spans
                    .program_trace(call)
                    .map(|trace| Frame::Core { event: &event, trace })
            }
            ProgramTrace::Answered(_) => None,
        };
        if let Some(frame) = frame {
            self.queue.append(&[frame])?;
            // Inline streams drain with the next turn publication. There is no parked reader.
            return Ok(self.surface == super::Surface::Agent);
        }
        Ok(false)
    }
}
