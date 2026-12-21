use super::{insert, messages};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Event<'a> {
    #[serde(borrow)]
    payload: Payload<'a>,
}
#[derive(Deserialize)]
struct Payload<'a> {
    #[serde(rename = "$case")]
    kind: &'a str,
    value: Message<'a>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message<'a> {
    role: u64,
    context_id: &'a str,
    task_id: &'a str,
    #[serde(borrow)]
    parts: Vec<Part<'a>>,
}
#[derive(Deserialize)]
struct Part<'a> {
    #[serde(borrow)]
    content: Content<'a>,
}
#[derive(Deserialize)]
struct Content<'a> {
    #[serde(rename = "$case")]
    kind: &'a str,
    value: &'a str,
}

pub(super) fn message(packet: &str) -> Option<Value> {
    let Event { payload } = serde_json::from_str(packet).ok()?;
    if payload.kind != "message" {
        return None;
    }
    let value = payload.value;
    let answer: String = value
        .parts
        .into_iter()
        .filter(|p| p.content.kind == "text")
        .map(|p| p.content.value)
        .collect();
    let mut result =
        json!({"kind":"message","succeeded":value.role==messages::AGENT,"text":answer,"contextId":value.context_id});
    if !value.task_id.is_empty() {
        insert(&mut result, "taskId", Value::from(value.task_id))
    }
    Some(result)
}
