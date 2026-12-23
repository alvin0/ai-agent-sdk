//! Projection of a native provider tool call into the public assistant event, with optional
//! payloads detached into bounded JSON or dropped when they cannot be.

use super::super::{Js, JsResult};
use super::{hook, public_message};

/// `{ type, callId, provider, name, status, input?, output? }` for one native tool call.
pub(super) fn native_tool_event<J: Js>(js: J, hooks: &J::Value, call: J::Value, provider: J::Value) -> JsResult<J> {
    let input = payload(js, hooks, js.get(&call, "arguments")?)?;
    let empty = js.numeric(&js.get(&js.get(&call, "content")?, "length")?) == Some(0.0);
    let output = if empty {
        js.undefined()
    } else {
        let content = public_message::content(js, &js.get(&call, "content")?)?;
        payload(js, hooks, content)?
    };
    let id = js.get(&call, "id")?;
    let name = js.get(&call, "name")?;
    let status = js.get(&call, "status")?;
    let known = ["started", "completed", "failed"]
        .iter()
        .any(|name| js.equal(&status, &js.string(name)));
    let event = js.record(&[
        ("type", js.string("assistant-native-tool")),
        ("callId", id),
        ("provider", provider),
        ("name", name),
        ("status", if known { status } else { js.string("unknown") }),
    ])?;
    for (key, value) in [("input", input), ("output", output)] {
        if !js.is_undefined(&value) {
            js.define(&event, key, &value)?;
        }
    }
    Ok(event)
}

/// `cloneJsonValue(value)`, or `undefined` when absent or not bounded JSON.
fn payload<J: Js>(js: J, hooks: &J::Value, value: J::Value) -> JsResult<J> {
    if js.is_undefined(&value) {
        return Ok(value);
    }
    match hook(js, hooks, "cloneJsonValue", &[value]) {
        Ok(clone) => Ok(clone),
        Err(error) => {
            js.caught(error)?;
            Ok(js.undefined())
        }
    }
}
