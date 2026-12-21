use super::{Js, JsResult};
use crate::{
    agent_loop::tool_result,
    io::bridge::policy::Fault,
    js_glue::{Type, promise::promise},
};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let first = js.get(args, "1")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("snapshot") => snapshot(js, &hooks, first, js.get(args, "2")?),
        Some("bytes") => bytes(js, first),
        Some("teardown") => {
            let stage = js.get(args, "2")?;
            let timeout = js.global_call("String", &[js.get(args, "3")?])?;
            let message = tool_result::teardown(&json!({
                "tool": js.text(&first), "stage": js.text(&stage), "timeout": js.text(&timeout)
            }));
            failure(
                js,
                &hooks,
                (message.as_str().unwrap_or_default(), "TOOL_TEARDOWN_TIMEOUT"),
                js.get(args, "4")?,
            )
        }
        Some("emit") => {
            let event = js.get(args, "2")?;
            promise(js, move |scope| async move {
                let emit = js.get(&first, "emit")?;
                let result = if js.nullish(&emit) {
                    Ok(js.undefined())
                } else {
                    let detached = js.call(&hooks, "detachedFrozen", &[event])?;
                    js.invoke(&emit, &first, &[detached])
                };
                scope.wait_result(result).await?;
                Ok(js.undefined())
            })
        }
        Some("code") => recover_text(js, "TOOL_FAILED", || {
            if js.type_of(&first) == Type::Object {
                let code = js.get(&first, "code")?;
                if js.type_of(&code) == Type::String {
                    return Ok(code);
                }
            }
            Ok(js.string("TOOL_FAILED"))
        }),
        Some("message") => recover_text(js, "tool failed with an unreadable error", || {
            let value = if js.is_instance(&first, &js.global_value("Error")?)? {
                js.get(&first, "message")?
            } else {
                first
            };
            js.global_call("String", &[value])
        }),
        Some("now") => js.call(&js.new_instance("Date", &[])?, "toISOString", &[]),
        _ => Err(js.error("TypeError", "Unknown scheduled tool result operation")),
    }
}

fn recover_text<J: Js>(js: J, fallback: &str, read: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    match read() {
        Ok(value) => Ok(value),
        Err(error) => {
            js.caught(error)?;
            Ok(js.string(fallback))
        }
    }
}

fn bytes<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let value = js.call(&js.global_value("JSON")?, "stringify", &[value])?;
    if js.is_undefined(&value) {
        return Err(js.error("TypeError", "tool result is not lossless JSON"));
    }
    let encoded = js.call(&js.new_instance("TextEncoder", &[])?, "encode", &[value])?;
    js.get(&encoded, "byteLength")
}

fn snapshot<J: Js>(js: J, hooks: &J::Value, mut result: J::Value, maximum: J::Value) -> JsResult<J> {
    let mut thrown = None;
    let limit = json!(js.numeric(&maximum));
    let policy = tool_result::snapshot(&limit, &mut |kind, _| {
        let effect = if kind == "bytes" {
            bytes(js, result.clone()).map(|value| json!(js.numeric(&value)))
        } else {
            js.call(hooks, "detachedFrozen", std::slice::from_ref(&result))
                .map(|value| {
                    result = value;
                    Value::Null
                })
        };
        effect.map_err(|error| {
            thrown = Some(error);
            Fault {
                handle: Some(0),
                ..Fault::new("Error", "Tool result snapshot failed")
            }
        })
    });
    let captured = match policy {
        Ok(Value::Null) => return Ok(result),
        Ok(failure) => js
            .parse(js.string(&failure.to_string()))
            .and_then(|failure| js.call(hooks, "detachedFrozen", &[failure])),
        Err(fault) => Err(thrown.unwrap_or_else(|| js.error(fault.name, &fault.message))),
    };
    match captured {
        Ok(result) => Ok(result),
        Err(error) => Err(js.throw(failure(
            js,
            hooks,
            (
                "tool result could not be detached as lossless structured data",
                "INVALID_TOOL_RESULT",
            ),
            js.caught(error)?,
        )?)),
    }
}

fn failure<J: Js>(js: J, hooks: &J::Value, (message, code): (&str, &str), cause: J::Value) -> JsResult<J> {
    let detail = js.record(&[("cause", cause)])?;
    let class = js.get(hooks, "ToolError")?;
    js.call(&class, "fatal", &[js.string(message), js.string(code), detail])
}
