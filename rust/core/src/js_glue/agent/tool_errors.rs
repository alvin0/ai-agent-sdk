use super::{Js, JsResult, overlay, sync_iterator};
use crate::{
    js_glue::Type,
    tool::errors::{self, ErrorContent, RenderPlan, Renderer},
};

pub(super) fn dispatch<J: Js>(js: J, operation: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let value = js.get(args, "0")?;
    match operation {
        "toolErrorCode" if js.is_undefined(&value) => Ok(js.string(errors::TOOL_ERROR_CODES.failed)),
        "toolErrorCode" => Ok(value),
        "toolErrorRendering" => {
            capture(js, &value)
                .checked(|function| js.type_of(function) == Type::Function)
                .map_err(|message| js.error("TypeError", message))?;
            Ok(value)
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

fn single<J: Js>(js: J, result: &J::Value) -> JsResult<J, Option<J::Value>> {
    let iterator = sync_iterator(js, &js.get(result, "content")?)?;
    let next = js.get(&iterator, "next")?;
    let first = js.invoke(&next, &iterator, &[])?;
    if js.truthy(&js.get(&first, "done")?) {
        return Ok(None);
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
    Ok((!extra).then_some(block))
}

fn original<J: Js>(js: J, result: &J::Value, block: &J::Value) -> JsResult<J, bool> {
    let text = js.get(block, "text")?;
    let message = js.get(&js.get(result, "error")?, "message")?;
    let expected = js.call(&js.string(errors::DEFAULT_CONTENT_PREFIX), "concat", &[message])?;
    Ok(js.equal(&text, &expected))
}

fn capture<J: Js>(js: J, rendering: &J::Value) -> Renderer<&J::Value> {
    let disabled = js.equal(rendering, &js.boolean(false));
    Renderer::capture(
        (!disabled && !js.is_undefined(rendering)).then_some(rendering),
        disabled,
    )
}

fn render<J: Js>(js: J, result: J::Value, rendering: J::Value) -> JsResult<J> {
    let failure = js.truthy(&js.get(&result, "isError")?);
    let renderer = capture(js, &rendering);
    let plan = errors::render_plan(
        renderer.mode(),
        failure,
        || single(js, &result),
        |block, fact| match fact {
            ErrorContent::Text => Ok(js.equal(&js.opt_get(block, "type")?, &js.string("text"))),
            ErrorContent::Original => original(js, &result, block),
        },
    )?;
    if plan == RenderPlan::Preserve {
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
    let rendered = renderer.invoke(|callback| -> JsResult<J, Option<J::Value>> {
        match js.invoke(callback, &js.undefined(), std::slice::from_ref(&view)) {
            Ok(text) => Ok(Some(text)),
            Err(error) => {
                js.caught(error)?;
                Ok(None)
            }
        }
    })?;
    let text = errors::rendering(
        rendered,
        |text| js.text(text).is_some_and(|value| errors::usable_rendering(&value)),
        fallback,
    )?;
    let block = js.record(&[("type", js.string("text")), ("text", text)])?;
    overlay(js, result, &[("content", js.array(&[block])?)])
}
