//! Track public child tool spans under the already admitted parent tool span.
use super::{Attributes, Fault, Input, Kind, Span, Spans, Status, WireFault};
use crate::run_engine::{program::Ending, trace::SpanRef};
use serde_json::json;

impl Spans {
    pub(in crate::run_engine::session_stream) fn program_trace(&self, call: &str) -> Option<SpanRef> {
        self.tools.get(call).cloned()
    }

    pub(in crate::run_engine::session_stream) fn open_program<'a>(
        &mut self,
        (parent, call, name): (&'a str, &'a str, &'a str),
        arguments: Option<&'a str>,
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
            input: arguments.map(Input::Arguments),
        }))
    }

    pub(in crate::run_engine::session_stream) fn close_program<'a>(
        &mut self,
        (call, ending): (&str, &Ending),
        at: &'a str,
    ) -> Option<Span<'a>> {
        let trace = self.tools.remove(call)?;
        let status = match ending.status {
            crate::run_engine::report::Status::Success => Status::Success,
            crate::run_engine::report::Status::Aborted => Status::Aborted,
            _ => Status::Error,
        };
        let error = ending
            .failure
            .as_ref()
            .map(|error| json!({"type": "ToolError", "message": error.message, "code": error.code}));
        Some(Span::SpanEnd {
            trace,
            at,
            status,
            output: None,
            usage: None,
            error,
        })
    }
}
