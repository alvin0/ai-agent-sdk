//! Borrow call arguments and result data directly while encoding a batch.
use super::{Frame, Kind, Serialize, SpanRef, Spans, Status, ToolCall, ToolResult, Value, WireFault};
use crate::run_engine::protocol::ToolFailure;

#[derive(Serialize)]
pub(in crate::run_engine::session_stream) struct Attributes<'a> {
    #[serde(rename = "gen_ai.operation.name")]
    operation: Kind,
    #[serde(rename = "gen_ai.tool.name")]
    name: &'a str,
    #[serde(rename = "gen_ai.tool.call.id")]
    id: &'a str,
    /// The run reused the result of an earlier call.
    #[serde(rename = "sdk.tool.recovered", skip_serializing_if = "Option::is_none")]
    recovered: Option<bool>,
}

#[derive(Serialize)]
#[serde(untagged)]
pub(in crate::run_engine::session_stream) enum Output<'a> {
    Value(&'a Value),
    Failure { error: &'a ToolFailure },
}

#[derive(Serialize)]
pub(in crate::run_engine::session_stream) struct Error<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    message: &'a str,
    code: &'a str,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub(in crate::run_engine::session_stream) enum ToolFrame<'a> {
    SpanStart {
        trace: SpanRef,
        at: &'a str,
        name: String,
        kind: Kind,
        attributes: Attributes<'a>,
        input: &'a str,
    },
    SpanEnd {
        trace: SpanRef,
        at: &'a str,
        status: Status,
        #[serde(skip_serializing_if = "Option::is_none")]
        output: Option<Output<'a>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<Error<'a>>,
    },
}

impl Spans {
    pub(super) fn start_tool<'a>(
        &mut self,
        (call, recovered): (&'a ToolCall, Option<bool>),
        at: &'a str,
        output: &mut Vec<Frame<'a>>,
    ) -> Result<SpanRef, WireFault> {
        let trace = self.trace.child(Kind::ExecuteTool).map_err(WireFault::Run)?;
        self.tools.insert(call.call_id.clone(), trace.clone());
        output.push(Frame::Tool(ToolFrame::SpanStart {
            trace: trace.clone(),
            at,
            kind: Kind::ExecuteTool,
            name: format!("execute_tool {}", call.tool_name),
            attributes: Attributes {
                operation: Kind::ExecuteTool,
                name: &call.tool_name,
                id: &call.call_id,
                recovered,
            },
            input: &call.raw_arguments,
        }));
        Ok(trace)
    }

    pub(super) fn end_tool<'a>(
        &mut self,
        (call, result): (&ToolCall, &'a ToolResult),
        at: &'a str,
        output: &mut Vec<Frame<'a>>,
    ) {
        let Some(trace) = self.tools.remove(&call.call_id) else {
            return;
        };
        let error = result.error.as_ref().map(|error| Error {
            kind: "ToolError",
            message: &error.message,
            code: &error.code,
        });
        let value = match &result.error {
            Some(error) => Some(Output::Failure { error }),
            None => result.value.as_ref().map(Output::Value),
        };
        output.push(Frame::Tool(ToolFrame::SpanEnd {
            trace,
            at,
            status: if result.is_error {
                Status::Error
            } else {
                Status::Success
            },
            output: value,
            error,
        }));
    }
}
