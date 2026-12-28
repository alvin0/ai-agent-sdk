//! Close the active trace spans before a retained host error is rethrown.
use super::{Facts, Frame, Span, SpanRef, Spans, Status, Value};

impl Spans {
    pub(super) fn end_active_operations<'a>(
        &mut self,
        facts: &Facts<'a>,
        reason: &super::Reason,
        output: &mut Vec<Frame<'a>>,
    ) {
        let failed_tool = facts
            .host_failure
            .and_then(crate::run_engine::failure_span::HostFailure::call_id);
        // The history can refuse the current result before its tool span closes.
        let refused = match reason {
            super::Reason::HistoryLimit { message } => Some(message),
            super::Reason::Error { failure } if failure.code == "INVALID_RUN_INPUT" => Some(&failure.message),
            _ => None,
        };
        if let Some(message) = refused
            && self.tools.len() == 1
            && let Some((_, trace)) = self.tools.pop_first()
        {
            output.push(Frame::Span(Span::SpanEnd {
                trace,
                at: facts.at,
                status: Status::Error,
                output: None,
                usage: None,
                error: Some(serde_json::json!({
                    "type": "ToolPublicationError", "message": message, "code": "TOOL_FAILED"
                })),
            }));
        }
        for (call, trace) in std::mem::take(&mut self.tools) {
            let failed = failed_tool == Some(call.as_str());
            Self::end_active((trace, failed), facts, output);
        }
        for trace in std::mem::take(&mut self.compactions).into_values() {
            Self::end_active((trace, false), facts, output);
        }
    }

    /// A program can end while its nested call is open. That call ends first.
    pub(super) fn end_children<'a>(&mut self, call: &str, facts: &Facts<'a>, output: &mut Vec<Frame<'a>>) {
        let Some(owner) = self.tools.get(call).cloned() else {
            return;
        };
        for (_, trace) in self.tools.extract_if(.., |_, trace| trace.is_child_of(&owner)) {
            Self::end_active((trace, false), facts, output);
        }
    }

    fn end_active<'a>((trace, failed): (SpanRef, bool), facts: &Facts<'a>, output: &mut Vec<Frame<'a>>) {
        let error = failed.then(|| host_diagnostic(facts)).flatten();
        output.push(Frame::Span(Span::SpanEnd {
            trace,
            at: facts.at,
            status: if failed { Status::Error } else { Status::Aborted },
            output: error
                .as_ref()
                .map(|error| super::Output::Other(serde_json::json!({ "error": error }))),
            usage: None,
            error,
        }));
    }
}

pub(super) fn host_diagnostic(facts: &Facts<'_>) -> Option<Value> {
    facts
        .host_failure
        .and_then(|failure| failure.diagnostic.as_ref())
        .map(crate::run_engine::FailureDiagnostic::event)
}
