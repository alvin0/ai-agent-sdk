//! Track public child tool spans under the already admitted parent tool span.
use super::{Attributes, Fault, Kind, Span, Spans, Status, WireFault};

impl Spans {
    pub(in crate::run_engine::session_stream) fn open_program<'a>(
        &mut self,
        (parent, call, name): (&'a str, &'a str, &'a str),
        at: &'a str,
    ) -> Result<Option<Span<'a>>, WireFault> {
        let Some(owner) = self.tools.get(parent) else {
            return Ok(None);
        };
        if self.tools.contains_key(call) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let trace = self
            .trace
            .child(Kind::ExecuteTool)
            .map_err(WireFault::Run)?
            .with_parent(owner);
        self.tools.insert(call.into(), trace.clone());
        let attributes = Attributes::Program {
            operation: Kind::ExecuteTool,
            name,
            call,
            parent,
        };
        Ok(Some(Span::SpanStart {
            trace,
            at,
            kind: Kind::ExecuteTool,
            name: format!("execute_tool {name}"),
            attributes,
            input: None,
        }))
    }

    pub(in crate::run_engine::session_stream) fn close_program<'a>(
        &mut self,
        (call, status): (&str, crate::run_engine::report::Status),
        at: &'a str,
    ) -> Option<Span<'a>> {
        let trace = self.tools.remove(call)?;
        let status = match status {
            crate::run_engine::report::Status::Success => Status::Success,
            crate::run_engine::report::Status::Aborted => Status::Aborted,
            _ => Status::Error,
        };
        Some(Span::SpanEnd {
            trace,
            at,
            status,
            output: None,
            usage: None,
            error: None,
        })
    }
}
