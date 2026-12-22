mod events;
mod history;

use super::{Js, JsResult, overlay};
use crate::{agent_loop::content, io::bridge::policy::Fault, js_glue::Type};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let input = js.get(args, "1")?;
    let other = js.get(args, "2")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("maintenance") => events::maintenance(js, input, other, hooks),
        Some("emit") => events::assistant(js, input, other),
        Some("classify") => classify(js, &input, &other, &js.get(args, "3")?),
        Some("invalid") => invalid(js, &input),
        Some("deduplicate") => history::deduplicate(js, &input, &other, &hooks),
        Some("timing") => {
            let value = policy::<J>(
                js,
                "turnContentTiming",
                json!([js.equal(&input, &js.boolean(true)), js.equal(&other, &js.boolean(true)),]),
                |_, _| Ok(Value::Null),
            )?;
            js.parse(js.string(&value.to_string()))
        }
        Some("recent") => history::recent(js, &input),
        Some("system") => system(js, &input, &other),
        Some("create") => create(js, &input, [other, js.get(args, "3")?], &hooks),
        Some("image") => image(js, &input).map(|value| js.boolean(value)),
        Some("record") => history::record(js, &input, other, js.get(args, "3")?),
        Some("answered") => history::answered(js, &input),
        Some("text") => text(js, &input),
        _ => Err(js.error("TypeError", "Unknown turn content operation")),
    }
}

fn policy<J: Js>(
    js: J,
    operation: &str,
    input: Value,
    mut effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    let mut thrown = None;
    let result = content::dispatch(operation, &input, &mut |kind, value| {
        effect(kind, value).map_err(|error| {
            thrown = Some(error);
            Fault {
                handle: Some(0),
                ..Fault::new("Error", "JavaScript turn content effect failed")
            }
        })
    });
    result.map_err(|error| {
        if error.handle == Some(0)
            && let Some(thrown) = thrown
        {
            return thrown;
        }
        js.error(error.name, &error.message)
    })
}

fn length<J: Js>(js: J, array: &J::Value) -> JsResult<J, u64> {
    let length = js.numeric(&js.get(array, "length")?).unwrap_or_default();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Array length is unsigned"
    )]
    let length = length as u64;
    Ok(length)
}

fn at<J: Js>(js: J, array: &J::Value, index: &Value) -> JsResult<J> {
    js.get(array, &index.as_u64().unwrap_or_default().to_string())
}

fn tag<J: Js>(js: J, target: &J::Value, key: &str) -> JsResult<J, Value> {
    Ok(json!(js.text(&js.get(target, key)?)))
}

fn classify<J: Js>(js: J, blocks: &J::Value, process: &J::Value, has_calls: &J::Value) -> JsResult<J> {
    let mut kept = Vec::new();
    let mut current = js.undefined();
    let input = json!({
        "length": length(js, blocks)?,
        "processRound": js.equal(process, &js.boolean(true)),
        "hasCalls": (js.type_of(has_calls) == Type::Boolean).then(|| js.truthy(has_calls)),
    });
    policy(js, "turnContentClassify", input, |kind, value| {
        match kind {
            "type" => {
                current = at(js, blocks, &value)?;
                return tag(js, &current, "type");
            }
            "unlabelled" => return Ok(json!(js.is_undefined(&js.get(&current, "phase")?))),
            "phase" => kept.push(overlay(
                js,
                current.clone(),
                &[(
                    "phase",
                    js.string(value.get(1).and_then(Value::as_str).unwrap_or_default()),
                )],
            )?),
            _ => kept.push(current.clone()),
        }
        Ok(Value::Null)
    })?;
    js.array(&kept)
}

fn invalid<J: Js>(js: J, blocks: &J::Value) -> JsResult<J> {
    let failure = policy(js, "turnContentInvalid", json!(length(js, blocks)?), |kind, index| {
        let block = at(js, blocks, &index)?;
        if kind == "arguments" {
            return Ok(json!(js.type_of(&js.get(&block, "arguments")?) == Type::String));
        }
        tag(js, &block, kind)
    })?;
    if failure.is_null() {
        Ok(js.undefined())
    } else {
        js.parse(js.string(&failure.to_string()))
    }
}

fn image<J: Js>(js: J, blocks: &J::Value) -> JsResult<J, bool> {
    let found = policy(js, "turnContentImage", json!(length(js, blocks)?), |kind, index| {
        let block = at(js, blocks, &index)?;
        if kind == "type" {
            return tag(js, &block, "type");
        }
        let matches =
            js.function(move |[item, _, _]| Ok(js.boolean(js.equal(&js.get(&item, "type")?, &js.string("image")))))?;
        Ok(json!(js.truthy(&js.call(
            &js.get(&block, "content")?,
            "some",
            &[matches]
        )?)))
    })?;
    Ok(found == true)
}

fn system<J: Js>(js: J, options: &J::Value, forced: &J::Value) -> JsResult<J> {
    let value = js.record(&[
        ("system", js.get(options, "system")?),
        ("commentary", js.get(options, "commentary")?),
        ("forced", forced.clone()),
    ])?;
    let wire = js.text(&js.stringify(value)?).unwrap_or_default();
    let input = serde_json::from_str(&crate::js_json_utf16::encode(&wire))
        .map_err(|error| js.error("SyntaxError", &error.to_string()))?;
    let value = policy::<J>(js, "turnContentSystem", input, |_, _| Ok(Value::Null))?;
    js.parse(js.string(&crate::js_json_utf16::decode_with(value.to_string(), false)))
}

fn create<J: Js>(js: J, options: &J::Value, [content, replay]: [J::Value; 2], hooks: &J::Value) -> JsResult<J> {
    let source = js.record(&[
        ("kind", js.string("model")),
        ("provider", js.get(&js.get(options, "config")?, "provider")?),
        ("model", js.get(&js.get(options, "config")?, "model")?),
    ])?;
    if !js.is_undefined(&replay) {
        js.define(&source, "replayState", &replay)?;
    }
    js.call(
        hooks,
        "createMessage",
        &[js.record(&[
            ("role", js.string("assistant")),
            ("content", content),
            ("source", source),
        ])?],
    )
}

fn text<J: Js>(js: J, blocks: &J::Value) -> JsResult<J> {
    let mut retained = std::collections::HashMap::new();
    let mut selected = Vec::new();
    policy(js, "turnContentText", json!(length(js, blocks)?), |kind, index| {
        let slot = index.as_u64().unwrap_or_default();
        if kind == "type" {
            let block = at(js, blocks, &index)?;
            let result = tag(js, &block, "type")?;
            retained.insert(slot, block);
            return Ok(result);
        }
        let block = retained
            .get(&slot)
            .ok_or_else(|| js.error("TypeError", "Missing turn content block"))?;
        if kind == "text" {
            let text = js.get(block, "text")?;
            if !js.nullish(&text) {
                selected.push(js.global_call("String", &[text])?);
            }
            return Ok(Value::Null);
        }
        tag(js, block, "phase")
    })?;
    js.call(&js.array(&selected)?, "join", &[js.string("")])
}
