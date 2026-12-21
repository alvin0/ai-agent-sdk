use super::{Js, JsResult, Scope};
use crate::js_glue::callback::callback_with;

pub(super) fn limits<J: Js>(js: J, options: &J::Value, defaults: &J::Value) -> JsResult<J> {
    resolve(js, options, defaults, None)
}

// Resume at the first explicitly supplied setting without replaying
// getters. A failed validation must precede the next property read.
pub(super) fn overrides<J: Js>(js: J, options: &J::Value, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let key = js.text(&js.get_static(args, "1")?).unwrap_or_default();
    let value = js.get_static(args, "2")?;
    resolve(
        js,
        options,
        &js.get_static(hooks, "MCP_SERVER_DEFAULTS")?,
        Some((key, value)),
    )
}

fn resolve<J: Js>(
    js: J,
    options: &J::Value,
    defaults: &J::Value,
    mut first: Option<(String, J::Value)>,
) -> JsResult<J> {
    let resolved = js.object()?;
    if first.is_some() {
        js.spread(&resolved, defaults.clone())?;
    }
    for key in [
        "maxExports",
        "maxDefinitionBytes",
        "maxInputBytes",
        "maxOutputBytes",
        "operationTimeoutMs",
        "teardownTimeoutMs",
        "observerTimeoutMs",
    ] {
        let value = match first.take() {
            Some((name, value)) if key == name => value,
            Some(pair) => {
                first = Some(pair);
                continue;
            }
            None => js.get_static(options, key)?,
        };
        let value = if js.nullish(&value) {
            js.get(defaults, key)?
        } else {
            value
        };
        if !js
            .numeric(&value)
            .is_some_and(|value| (1.0..=9_007_199_254_740_991.0).contains(&value) && value.fract() == 0.0)
        {
            return Err(js.error(
                "RangeError",
                &format!("MCP server {key} must be a positive safe integer"),
            ));
        }
        js.set_static(&resolved, key, &value)?;
    }
    Ok(resolved)
}

pub(super) fn assert_identity<J: Js>(js: J, value: J::Value, field: J::Value) -> JsResult<J> {
    let trimmed = js.call(&value, "trim", &[])?;
    if js.equal(&trimmed, &js.string("")) {
        let message = js.call(&js.string(""), "concat", &[field, js.string(" must not be empty")])?;
        return Err(js.throw(js.new_instance("TypeError", &[message])?));
    }
    Ok(js.undefined())
}

pub(super) fn bytes<J: Js>(js: J, input: J::Value) -> JsResult<J> {
    let encoded = js.call(&js.global_value("JSON")?, "stringify", &[input])?;
    if js.is_undefined(&encoded) {
        return Err(js.error("TypeError", "MCP server value is not JSON serializable"));
    }
    js.utf8_bytes(&encoded)
        .map(|size| js.number(size))
        .ok_or_else(|| js.error("TypeError", "MCP server value is not JSON serializable"))
}

pub(super) async fn report_error<J: Js>(
    js: J,
    scope: &Scope<J>,
    options: &J::Value,
    report: (J::Value, J::Value, J::Value, J::Value),
) -> JsResult<J, ()> {
    if js.is_undefined(&js.get(options, "onError")?) {
        return Ok(());
    }
    let (error, context, hooks, timeout) = report;
    let state = js.record(&[("options", options.clone()), ("error", error), ("context", context)])?;
    let callback = callback_with(js, &state, |js, state, _| {
        let options = js.get(&state, "options")?;
        let callback = js.get(&options, "onError")?;
        if js.nullish(&callback) {
            return Ok(js.undefined());
        }
        let context = js.call(&js.global_value("Object")?, "freeze", &[js.get(&state, "context")?])?;
        js.invoke(&callback, &options, &[js.get(&state, "error")?, context])
    })?;
    let owner = js.record(&[("notify", callback)])?;
    let pending = super::effect::invoke(js, &hooks, (&owner, "notify", &[]), &js.undefined())?;
    let settle = js.get(&hooks, "waitForSettlement")?;
    scope
        .wait_result(js.invoke(&settle, &js.undefined(), &[pending, timeout]))
        .await?;
    Ok(())
}

pub(super) fn error_message<J: Js>(js: J, options: &J::Value, error: J::Value, fallback: &str) -> JsResult<J> {
    if !js.equal(&js.get(options, "exposeInternalErrors")?, &js.boolean(true)) {
        return Ok(js.string(fallback));
    }
    if js.is_instance(&error, &js.global_value("Error")?)? {
        let message = js.get(&error, "message")?;
        let length = js.get(&message, "length")?;
        let length = js.global_call("Number", &[length])?;
        if js.numeric(&length).is_some_and(|length| length > 0.0) {
            return js.get(&error, "message");
        }
    }
    js.global_call("String", &[error])
}
