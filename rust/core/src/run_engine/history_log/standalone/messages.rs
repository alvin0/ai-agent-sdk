//! Journal event constructors used by applications and the live request path.
use super::{HistoryEvent, HistoryWrite, Message, Operation, Write};
use crate::{
    model::{ContentBlock, ExtraFields},
    run_engine::{ToolResult, agent::Error},
};
use serde_json::{Value, json};
use std::sync::Arc;

impl ContentBlock {
    /// A complete call with structured arguments. The model transcript holds their JSON text.
    pub fn tool_call(id: impl Into<String>, name: impl Into<String>, arguments: Value) -> Self {
        Self::raw_tool_call(id.into(), name.into(), arguments.to_string())
    }

    pub(in crate::run_engine) fn raw_tool_call(id: String, name: String, arguments: String) -> Self {
        Self {
            kind: "tool-call".into(),
            fields: ExtraFields::from_iter([
                ("id".into(), Value::String(id)),
                ("name".into(), Value::String(name)),
                ("arguments".into(), arguments.into()),
            ]),
        }
    }
}

impl Message {
    /// Identify a model-authored reply. No optional provider metadata is added.
    pub fn assistant(
        id: impl Into<String>,
        provider: impl Into<String>,
        model: impl Into<String>,
        blocks: impl IntoIterator<Item = ContentBlock>,
    ) -> Self {
        let source = json!({"kind":"model","provider":provider.into(),"model":model.into()});
        Self {
            role: "assistant".into(),
            content: blocks.into_iter().collect(),
            extra: ExtraFields::from_iter([("id".into(), Value::String(id.into())), ("source".into(), source)]),
        }
    }
}

impl ToolResult {
    pub(in crate::run_engine) fn history_block(&self, call_id: &str, explicit: bool) -> ContentBlock {
        let mut fields = ExtraFields::from_iter([
            ("toolCallId".into(), json!(call_id)),
            ("content".into(), json!(self.content)),
        ]);
        if explicit || self.is_error {
            fields.insert("isError".into(), json!(self.is_error));
        }
        ContentBlock {
            kind: "tool-result".into(),
            fields,
        }
    }
}

impl HistoryWrite {
    pub(super) fn event(event: HistoryEvent) -> Self {
        Self(Write {
            event,
            surface_op: Operation::default(),
        })
    }

    /// Add an assistant message. By default it is complete and carries no usage or omitted images.
    pub fn assistant(message: Message) -> Self {
        Self::event(HistoryEvent::Assistant {
            message: Arc::new(message),
            interrupted: None,
            omitted_images: None,
            usage: None,
        })
    }

    /// Record a tool invocation without adding another copy of its model message.
    pub fn tool_call(id: impl Into<String>, name: impl Into<String>, arguments: impl Into<String>) -> Self {
        Self::event(HistoryEvent::ToolCall {
            call_id: id.into(),
            name: name.into(),
            raw_arguments: arguments.into(),
        })
    }

    /// Store a tool result with its own message ID and the matching call ID.
    /// Successful replies omit the optional error flag.
    pub fn tool_result(
        id: impl Into<String>,
        call_id: impl Into<String>,
        name: impl Into<String>,
        result: ToolResult,
    ) -> Result<Self, Error> {
        let call_id = call_id.into();
        let source = json!({"kind":"tool","callId":call_id,"name":name.into()});
        let message = Message {
            role: "user".into(),
            content: vec![result.history_block(&call_id, false)],
            extra: ExtraFields::from_iter([("id".into(), Value::String(id.into())), ("source".into(), source)]),
        };
        Ok(Self::event(HistoryEvent::ToolResult {
            call_id,
            message: Arc::new(message),
            undefined_fields: result.undefined_fields.clone(),
            result: Arc::new(result.checked().map_err(crate::run_engine::WireFault::Run)?),
        }))
    }
}
