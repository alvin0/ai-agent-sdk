//! Conversation ids, user messages, deferreds and session tool catalogs.

use super::{Js, JsResult};
use crate::js_glue::{
    Type,
    agent::{
        each, is_catalog,
        turn_support::{argument, blank},
    },
    callback::callback_with,
    promise::Deferred,
};

/// A supplied id when it is valid, otherwise a fresh random one.
pub(super) fn conversation_id<J: Js>(js: J, value: J::Value, hooks: &J::Value) -> JsResult<J> {
    if js.is_undefined(&value) {
        return js.call(hooks, "systemRandomId", &[]);
    }
    let text = js.text(&value).unwrap_or_default();
    if blank(&text) || text.encode_utf16().count() > 256 {
        return Err(js.error(
            "TypeError",
            crate::agent_definition::session_options::INVALID_CONVERSATION,
        ));
    }
    Ok(value)
}

/// A string becomes a text message; a user message is frozen as given.
pub(super) fn user_message<J: Js>(js: J, input: J::Value, hooks: &J::Value) -> JsResult<J> {
    let kind = if js.type_of(&input) == Type::String {
        js.string("string")
    } else {
        js.get(&input, "role")?
    };
    let state = js.record(&[("input", input), ("hooks", hooks.clone()), ("result", js.undefined())])?;
    let effect = callback_with(js, &state, |js, state, args| {
        let factory = if js.text(&argument(js, args, 0)).as_deref() == Some("text") {
            "createTextMessage"
        } else {
            "freezeMessage"
        };
        let message = js.call(&js.get(&state, "hooks")?, factory, &[js.get(&state, "input")?])?;
        js.set(&state, "result", &message)?;
        Ok(js.undefined())
    })?;
    js.call(hooks, "agentPolicy", &[js.string("sessionInputMessage"), kind, effect])?;
    js.get(&state, "result")
}

pub(super) fn deferred<J: Js>(js: J) -> JsResult<J> {
    let Deferred {
        promise,
        resolve,
        reject,
    } = Deferred::new(js)?;
    js.record(&[("promise", promise), ("resolve", resolve), ("reject", reject)])
}

/// Defined, additional and generated tools in one registry, or undefined without any.
pub(super) fn tool_catalog<J: Js>(
    js: J,
    [defined, additional, generated]: [J::Value; 3],
    hooks: &J::Value,
) -> JsResult<J> {
    let defined = js.elements(&defined)?;
    let generated = if js.is_undefined(&generated) {
        Vec::new()
    } else {
        js.elements(&generated)?
    };
    if defined.is_empty() && js.is_undefined(&additional) && generated.is_empty() {
        return Ok(js.undefined());
    }
    let registry = js.construct(&js.get(hooks, "ToolRegistry")?, &[])?;
    register(js, &registry, defined)?;
    if !js.is_undefined(&additional) {
        register(js, &registry, additional_tools(js, &additional)?)?;
    }
    register(js, &registry, generated)?;
    Ok(registry)
}

fn register<J: Js>(js: J, registry: &J::Value, tools: Vec<J::Value>) -> JsResult<J, ()> {
    for tool in tools {
        js.call(registry, "register", &[tool])?;
    }
    Ok(())
}

fn additional_tools<J: Js>(js: J, additional: &J::Value) -> JsResult<J, Vec<J::Value>> {
    if !is_catalog(js, additional)? {
        return each(js, additional);
    }
    let mut tools = Vec::new();
    for name in js.elements(&js.call(additional, "names", &[])?)? {
        let tool = js.call(additional, "get", &[name])?;
        if !js.is_undefined(&tool) {
            tools.push(tool);
        }
    }
    Ok(tools)
}
