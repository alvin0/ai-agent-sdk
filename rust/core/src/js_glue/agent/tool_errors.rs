use super::{Js, JsResult, overlay, sync_iterator};
use crate::{js_glue::Type, tool::errors};

pub(super) fn dispatch<J: Js>(js: J, operation: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let value = js.get(args, "0")?;
    match operation {
        "toolErrorCode" if js.is_undefined(&value) => Ok(js.string("TOOL_FAILED")),
        "toolErrorCode" => Ok(value),
        "toolErrorRendering" => {
            if js.is_undefined(&value) || js.equal(&value, &js.boolean(false)) || js.type_of(&value) == Type::Function {
                Ok(value)
            } else {
                Err(js.error("TypeError", "toolErrorRendering must be false or a function"))
            }
        }
        "renderToolError" => render(js, value, js.get(args, "1")?),
        "toolErrorDisposition" => {
            let fatal = has_disposition(js, &value, hooks, errors::FATAL)?;
            Ok(js.string(errors::disposition(fatal)))
        }
        _ => {
            let public_only = js.truthy(&js.get(args, "1")?);
            let explicit = public_only && has_disposition(js, &value, hooks, errors::RESPOND)?;
            if errors::hide_exception(public_only, explicit) {
                let class = js.get(hooks, "ToolError")?;
                js.call(&class, "respondToModel", &[js.string(errors::PRIVATE_PROGRAM_FAILURE)])
            } else {
                Ok(value)
            }
        }
    }
}

fn has_disposition<J: Js>(js: J, value: &J::Value, hooks: &J::Value, kind: &str) -> JsResult<J, bool> {
    Ok(js.is_instance(value, &js.get(hooks, "ToolError")?)?
        && js.equal(&js.get(value, "disposition")?, &js.string(kind)))
}

fn default_content<J: Js>(js: J, result: &J::Value) -> JsResult<J, bool> {
    let iterator = sync_iterator(js, &js.get(result, "content")?)?;
    let next = js.get(&iterator, "next")?;
    let first = js.invoke(&next, &iterator, &[])?;
    if js.truthy(&js.get(&first, "done")?) {
        return Ok(false);
    }
    let block = js.get(&first, "value")?;
    let mut extra = false;
    loop {
        let entry = js.invoke(&next, &iterator, &[])?;
        if js.truthy(&js.get(&entry, "done")?) {
            break;
        }
        js.get(&entry, "value")?;
        extra = true;
    }
    if extra || !js.equal(&js.opt_get(&block, "type")?, &js.string("text")) {
        return Ok(false);
    }
    let text = js.get(&block, "text")?;
    let message = js.get(&js.get(result, "error")?, "message")?;
    let expected = js.call(&js.string(errors::DEFAULT_CONTENT_PREFIX), "concat", &[message])?;
    Ok(js.equal(&text, &expected))
}

fn render<J: Js>(js: J, result: J::Value, rendering: J::Value) -> JsResult<J> {
    if !js.truthy(&js.get(&result, "isError")?)
        || js.equal(&rendering, &js.boolean(false))
        || !default_content(js, &result)?
    {
        return Ok(result);
    }
    let code = js.get(&js.get(&result, "error")?, "code")?;
    let message = js.get(&js.get(&result, "error")?, "message")?;
    let view = js.record(&[("code", code), ("message", message)])?;
    let view = js.call(&js.global_value("Object")?, "freeze", &[view])?;
    let fallback = || {
        js.call(
            &js.string(errors::CODE_PREFIX),
            "concat",
            &[
                js.get(&view, "code")?,
                js.string(errors::CODE_SEPARATOR),
                js.get(&view, "message")?,
            ],
        )
    };
    let text = if js.is_undefined(&rendering) {
        fallback()?
    } else {
        match js.invoke(&rendering, &js.undefined(), std::slice::from_ref(&view)) {
            Ok(text) => text,
            Err(error) => {
                js.caught(error)?;
                fallback()?
            }
        }
    };
    let text = if js.text(&text).is_some_and(|value| errors::usable_rendering(&value)) {
        text
    } else {
        fallback()?
    };
    let block = js.record(&[("type", js.string("text")), ("text", text)])?;
    overlay(js, result, &[("content", js.array(&[block])?)])
}
