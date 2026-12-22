//! Team tool arguments: the policy reads only the fields it asks for, from a validated object.

use super::super::{Js, JsResult, Type, callback::bind_callback};

/// `{ target, message }` for the A2A message tool.
pub(super) fn message_tool<J: Js>(js: J, hooks: &J::Value, raw: J::Value) -> JsResult<J> {
    let value = js.call(hooks, "validateTeamObject", &[raw, js.string("A2A tool arguments")])?;
    let effect = bind_callback(js, &value, move |[value, key, _]| {
        if js.equal(&key, &js.string("keys")) {
            return js.call(&js.global_value("Object")?, "keys", &[value]);
        }
        let field = js.get(&value, &js.text(&key).unwrap_or_default())?;
        Ok(if js.type_of(&field) == Type::String {
            field
        } else {
            js.null()
        })
    })?;
    js.call(
        hooks,
        "agentPolicy",
        &[
            js.string("teamArguments"),
            js.record(&[("kind", js.string("message"))])?,
            effect,
        ],
    )
}

/// `{ targets, timeoutMs? }` for `wait_agents`.
pub(super) fn wait_tool<J: Js>(js: J, hooks: &J::Value, raw: J::Value) -> JsResult<J> {
    let value = js.call(hooks, "validateTeamObject", &[raw, js.string("wait_agents arguments")])?;
    let state = js.record(&[
        ("value", value),
        ("targets", js.array(&[])?),
        ("timeout", js.undefined()),
    ])?;
    let effect = bind_callback(js, &state, move |[state, key, payload]| {
        wait_fact(js, &state, js.text(&key).as_deref(), payload)
    })?;
    let names = js.call(
        hooks,
        "agentPolicy",
        &[
            js.string("teamArguments"),
            js.record(&[("kind", js.string("wait"))])?,
            effect,
        ],
    )?;
    let result = js.record(&[("targets", js.call(hooks, "deepFreeze", &[names])?)])?;
    let timeout = js.get(&state, "timeout")?;
    if !js.is_undefined(&timeout) {
        js.define(&result, "timeoutMs", &timeout)?;
    }
    Ok(result)
}

fn wait_fact<J: Js>(js: J, state: &J::Value, key: Option<&str>, payload: J::Value) -> JsResult<J> {
    let value = js.get(state, "value")?;
    match key {
        Some("keys") => js.call(&js.global_value("Object")?, "keys", &[value]),
        Some("length") => {
            if !js.is_array(&js.get(&value, "targets")?)? {
                return Ok(js.number(0.0));
            }
            let targets = js.get(&value, "targets")?;
            js.set(state, "targets", &targets)?;
            js.get(&targets, "length")
        }
        Some("timeout") => {
            let timeout = js.get(&value, "timeoutMs")?;
            js.set(state, "timeout", &timeout)?;
            Ok(js.boolean(js.is_undefined(&timeout) || js.type_of(&timeout) == Type::Number))
        }
        _ => {
            let index = js.text(&js.global_call("String", &[payload])?).unwrap_or_default();
            let target = js.get(&js.get(state, "targets")?, &index)?;
            Ok(if js.type_of(&target) == Type::String {
                target
            } else {
                js.null()
            })
        }
    }
}
