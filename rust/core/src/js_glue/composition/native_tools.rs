use super::{from_host, to_host};
use crate::js_glue::{Js, JsResult, Type, session::freeze};
use serde_json::{Value, json};

use crate::composition::native_tools::{NATIVE_CODE, NATIVE_LIMIT, NATIVE_MESSAGE};

pub(super) fn capture<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let input = js.get(args, "0")?;
    let hooks = js.get(args, "1")?;
    let choice = js.truthy(&js.get(args, "2")?);
    if js.is_undefined(&input) {
        return if choice { Ok(input) } else { freeze(js, js.array(&[])?) };
    }
    let result = if choice {
        tool_choice(js, &hooks, input)
    } else {
        tools(js, &hooks, input)
    };
    result.or_else(|error| {
        let cause = js.caught(error)?;
        let ctor = js.get(&hooks, "AgentSdkError")?;
        if !choice && js.is_instance(&cause, &ctor)? && js.equal(&js.get(&cause, "code")?, &js.string(NATIVE_CODE)) {
            return Err(js.throw(cause));
        }
        Err(invalid(js, &hooks, Some(cause))?)
    })
}

fn tools<J: Js>(js: J, hooks: &J::Value, input: J::Value) -> JsResult<J> {
    let rows = invoke(js, hooks, "arrayData", &[input, js.number(f64::from(NATIVE_LIMIT))])?;
    let tools = js
        .elements(&rows)?
        .into_iter()
        .map(|row| {
            let clone = invoke(js, hooks, "cloneJsonObject", &[row])?;
            let value = validate(js, hooks, "nativeToolConfig", &from_host(js, clone.clone())?)?;
            super::session_config::copy_defined(js, &value, &clone, &["maxUses", "partialImages"])?;
            invoke(js, hooks, "deepFreeze", &[value])
        })
        .collect::<JsResult<J, Vec<_>>>()?;
    freeze(js, js.array(&tools)?)
}

fn tool_choice<J: Js>(js: J, hooks: &J::Value, input: J::Value) -> JsResult<J> {
    if matches!(js.text(&input).as_deref(), Some("auto" | "none" | "required")) {
        return Ok(input);
    }
    let input = invoke(js, hooks, "objectValue", &[input])?;
    let keys = js.call(&js.global_value("Reflect")?, "ownKeys", std::slice::from_ref(&input))?;
    if js
        .elements(&keys)?
        .iter()
        .any(|key| !matches!(js.text(key).as_deref(), Some("type" | "name")))
    {
        return Err(invalid(js, hooks, None)?);
    }
    let kind = invoke(js, hooks, "ownData", &[input.clone(), js.string("type")])?;
    let name = invoke(js, hooks, "ownData", &[input, js.string("name")])?;
    let scalars = json!({"type": super::scalar(js, kind)?,
        "name": if js.type_of(&name) == Type::String { from_host(js, name)? } else { Value::Null }});
    freeze(js, validate(js, hooks, "nativeToolChoice", &scalars)?)
}

fn validate<J: Js>(js: J, hooks: &J::Value, operation: &str, input: &Value) -> JsResult<J> {
    let result = crate::composition::dispatch(operation, input, &mut |_, _| Ok(Value::Null));
    match result {
        Ok(value) => to_host(js, &value),
        Err(fault) if fault.get("name").and_then(Value::as_str) == Some("TypeError") => Err(js.error(
            "TypeError",
            fault.get("message").and_then(Value::as_str).unwrap_or_default(),
        )),
        Err(_) => Err(invalid(js, hooks, None)?),
    }
}

fn invalid<J: Js>(js: J, hooks: &J::Value, cause: Option<J::Value>) -> JsResult<J, J::Error> {
    let options = match cause {
        Some(cause) if !js.is_undefined(&cause) => js.record(&[("cause", cause)])?,
        _ => js.undefined(),
    };
    Ok(js.throw(js.construct(
        &js.get(hooks, "AgentSdkError")?,
        &[js.string(NATIVE_MESSAGE), js.string(NATIVE_CODE), options],
    )?))
}

fn invoke<J: Js>(js: J, hooks: &J::Value, operation: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, operation)?, &js.undefined(), args)
}
