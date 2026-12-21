use crate::{model::Message, run_engine::turn::Round};
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
#[serde(untagged)]
pub(in crate::run_engine::session_stream) enum Output<'a> {
    Root {
        reason: &'a crate::run_engine::Reason,
        text: &'a str,
    },
    Chat {
        text: std::borrow::Cow<'a, str>,
        commentary: Vec<&'a Value>,
        reasoning: Vec<&'a Value>,
        #[serde(rename = "toolCalls")]
        calls: usize,
    },
    Other(Value),
}

pub(super) fn summarize(message: &Message, marker_reply: bool) -> Output<'_> {
    let text = Round::message_text(&message.content).unwrap_or_default();
    let commentary = message
        .content
        .iter()
        .filter(|block| block.kind == "text" && block.fields.get("phase").and_then(Value::as_str) == Some("commentary"))
        .filter_map(|block| block.fields.get("text"))
        .collect::<Vec<_>>();
    let reasoning = message
        .content
        .iter()
        .filter(|block| block.kind == "reasoning")
        .filter_map(|block| block.fields.get("text"))
        .collect::<Vec<_>>();
    let calls = message.content.iter().filter(|block| block.kind == "tool-call").count();
    let text = if marker_reply {
        crate::agent_mode::control_names::UNCHANGED_ANSWER_MARKER.into()
    } else {
        text
    };
    Output::Chat {
        text,
        commentary,
        reasoning,
        calls,
    }
}
