//! Session glue: conversation ids, input admission, lifecycle driving and span accounting.

mod common;
mod compaction;
mod input;
mod lifecycle;

use super::{Js, JsResult};

/// Session helpers reached through `agentGlue('sessionSupport', [operation, ...args], hooks)`.
pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    if operation == "conversationId" {
        return common::conversation_id(js, js.get_static(args, "1")?, &hooks);
    }
    other(js, &operation, args, hooks)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn other<J: Js>(js: J, operation: &str, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let [a, b, c, d] = [
        js.get_static(args, "1")?,
        js.get_static(args, "2")?,
        js.get_static(args, "3")?,
        js.get_static(args, "4")?,
    ];
    match operation {
        "newConversationId" => js.call_static(&hooks, "systemRandomId", &[]),
        "userMessage" => common::user_message(js, a, &hooks),
        "isUserMessage" => Ok(js.boolean(js.equal(&js.get_static(&a, "role")?, &js.string("user")))),
        "deferred" => common::deferred(js),
        "toolCatalog" => common::tool_catalog(js, [a, b, c], &hooks),
        "appendInput" => input::append(js, [a, b, c, d], &hooks),
        "beginLifecycle" => input::begin(js, [a, b, c], hooks),
        "appendLifecycleInput" => input::append_lifecycle(js, [a, b, c], hooks),
        "driveLifecycle" => lifecycle::drive(js, [a, b, c, d], hooks),
        "compact" => compaction::compact(js, a, hooks),
        _ => Err(js.error("TypeError", "Unknown session support operation")),
    }
}
