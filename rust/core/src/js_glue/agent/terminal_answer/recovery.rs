use super::{Js, JsResult, overlay};
use crate::{agent_loop::terminal, io::bridge::policy::Fault, js_glue::Type, js_json_utf16};
use serde_json::{Value, json};

pub(super) fn message<J: Js>(js: J, input: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let reason = js.get(input, "reason")?;
    let kind = js.text(&js.opt_get(&reason, "kind")?);
    let budget = if kind.as_deref() == Some("budget-exhausted") {
        js.text(&js.get(&js.get(input, "reason")?, "budget")?)
    } else {
        None
    };
    let mut entries = js.undefined();
    let mut thrown = None;
    let text = terminal::recovery(&json!({"kind": kind, "budget": budget}), &mut |effect, payload| {
        let result = if effect == "entries" {
            (|| {
                entries = js.call(&js.get(input, "history")?, "entries", &[])?;
                rows(js, &entries)
            })()
        } else {
            read(js, (input, &entries), effect, &payload)
        };
        result.and_then(|value| encode(js, value)).map_err(|error| {
            thrown = Some(js.caught(error));
            Fault {
                handle: Some(0),
                ..Fault::new("Error", "Terminal recovery effect failed")
            }
        })
    })
    .map_err(|fault| match thrown {
        Some(Ok(original)) => js.throw(original),
        Some(Err(error)) => error,
        None => js.error(fault.name, &fault.message),
    })?;
    let text = decode(js, text)?;
    let block = js.record(&[
        ("type", js.string("text")),
        ("text", text),
        ("phase", js.string("final-answer")),
    ])?;
    let source = js.record(&[("kind", js.string("app")), ("producer", js.string("terminal-recovery"))])?;
    let input = js.record(&[
        ("role", js.string("assistant")),
        ("source", source),
        ("content", js.array(&[block])?),
    ])?;
    js.call(hooks, "createMessage", &[input])
}

fn encode<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    let value = js.stringify(value)?;
    let value = js.text(&value).unwrap_or_default();
    let input = js_json_utf16::encode(&value);
    serde_json::from_str(&input).map_err(|error| js.error("TypeError", &error.to_string()))
}

fn decode<J: Js>(js: J, value: Value) -> JsResult<J> {
    js.parse(js.string(&js_json_utf16::decode_with(value.to_string(), true)))
}

fn rows<J: Js>(js: J, entries: &J::Value) -> JsResult<J> {
    let map = js.function(move |[row, _, _]| row_facts(js, &row))?;
    js.call(entries, "map", &[map])
}

fn row_facts<J: Js>(js: J, row: &J::Value) -> JsResult<J> {
    let seq = js.get(row, "seq")?;
    let event = js.get(row, "event")?;
    let kind = js.get(&event, "kind")?;
    if js.equal(&kind, &js.string("tool-call")) {
        let id = js.global_call("String", &[js.get(&event, "callId")?])?;
        return js.array(&[seq, js.get(&event, "kind")?, id, js.get(&event, "name")?]);
    }
    if js.equal(&js.get(&event, "kind")?, &js.string("tool-result"))
        && !js.truthy(&js.get(&js.get(&event, "result")?, "isError")?)
        && !js.truthy(&js.opt_get(&js.get(&js.get(&event, "result")?, "meta")?, "declined")?)
    {
        let id = js.global_call("String", &[js.get(&event, "callId")?])?;
        return js.array(&[seq, js.get(&event, "kind")?, id]);
    }
    let human = js.equal(&js.get(&event, "kind")?, &js.string("user"))
        && js.equal(
            &js.get(&js.get(&js.get(&event, "message")?, "source")?, "kind")?,
            &js.string("user"),
        );
    js.array(&[seq, if human { js.string("human") } else { js.null() }])
}

fn read<J: Js>(js: J, (input, entries): (&J::Value, &J::Value), effect: &str, payload: &Value) -> JsResult<J> {
    match effect {
        "text" => {
            let text = js.get(input, "text")?;
            Ok(if js.nullish(&text) { js.string("") } else { text })
        }
        "exempt" => {
            let tools = js.get(input, "tools")?;
            let tool = if js.nullish(&tools) {
                js.undefined()
            } else {
                js.call(&tools, "get", &[decode(js, payload.clone())?])?
            };
            Ok(js.boolean(js.equal(&js.opt_get(&tool, "budgetExempt")?, &js.boolean(true))))
        }
        "result" => {
            let row = js.get(entries, &payload.to_string())?;
            let event = js.get(&row, "event")?;
            let content = js.get(&js.get(&event, "result")?, "content")?;
            let map = js.function(move |[block, _, _]| {
                if js.equal(&js.get(&block, "type")?, &js.string("text")) {
                    js.array(&[js.get(&block, "text")?])
                } else {
                    js.array(&[])
                }
            })?;
            let text = js.call(&content, "flatMap", &[map])?;
            js.call(&text, "join", &[js.string("\n")])
        }
        _ => format(js, input, payload),
    }
}

fn format<J: Js>(js: J, input: &J::Value, payload: &Value) -> JsResult<J> {
    let callback = js.get(input, "format")?;
    if js.nullish(&callback) {
        return Ok(js.null());
    }
    let view = overlay(
        js,
        decode(js, payload.clone())?,
        &[("reason", js.get(input, "reason")?)],
    )?;
    let value = js.invoke(&callback, input, &[view])?;
    Ok(if js.type_of(&value) == Type::String {
        value
    } else {
        js.null()
    })
}
