use super::{Js, JsResult, bind_callback, policy};
use crate::js_glue::Type;

pub(super) fn parse<J: Js>(js: J, hooks: &J::Value, [kind, raw, options]: [J::Value; 3]) -> JsResult<J> {
    let options = if js.is_undefined(&options) {
        js.object()?
    } else {
        options
    };
    let object = js.type_of(&raw) == Type::Object && !js.is_array(&raw)?;
    let input = js.record(&[
        ("kind", kind.clone()),
        ("object", js.boolean(object)),
        ("full", js.opt_get(&options, "full")?),
        ("sender", js.opt_get(&options, "sender")?),
    ])?;
    let data = js.record(&[("raw", raw), ("options", options)])?;
    let effect = bind_callback(js, &data, move |[data, name, value]| {
        parse_effect(js, &data, &name, value)
    })?;
    let result = policy(js, hooks, "tools.parse", [input, effect])?;
    if js.equal(&kind, &js.string("wait_agents")) {
        let targets = js.get(&result, "targets")?;
        if js.truthy(&js.get(&targets, "length")?) {
            js.call(&js.global_value("Object")?, "freeze", &[targets])?;
        }
        let timeout = js.get(&data, "timeout")?;
        if js.type_of(&timeout) == Type::Number {
            js.set(&result, "timeoutMs", &timeout)?;
        }
    }
    Ok(result)
}

fn parse_effect<J: Js>(js: J, data: &J::Value, name: &J::Value, value: J::Value) -> JsResult<J> {
    let raw = js.get(data, "raw")?;
    match js.text(name).as_deref() {
        Some("keys") => js.call(&js.global_value("Object")?, "keys", &[raw]),
        Some("field") => js.call(&js.global_value("Reflect")?, "get", &[raw, value]),
        Some("interrupt") => {
            if js.is_undefined(&js.get(&raw, "interrupt")?) {
                return Ok(js.null());
            }
            if js.type_of(&js.get(&raw, "interrupt")?) != Type::Boolean {
                return Ok(js.string("invalid"));
            }
            js.get(&raw, "interrupt")
        }
        Some("missingTargets") => Ok(js.boolean(js.is_undefined(&js.get(&raw, "targets")?))),
        Some("targets") => js.opt_call(&js.get(data, "options")?, "targets", &[]),
        Some("timeout") => {
            let timeout = js.get(&raw, "timeout_ms")?;
            let timeout = if js.nullish(&timeout) {
                js.get(&raw, "timeoutMs")?
            } else {
                timeout
            };
            js.set(data, "timeout", &timeout)?;
            js.record(&[
                ("present", js.boolean(!js.is_undefined(&timeout))),
                ("number", js.boolean(js.type_of(&timeout) == Type::Number)),
                ("value", timeout),
            ])
        }
        _ => Ok(js.undefined()),
    }
}

pub(super) fn guidance_effect<J: Js>(js: J, hooks: &J::Value, options: J::Value, name: &J::Value) -> JsResult<J> {
    match js.text(name).as_deref() {
        Some("validate") => {
            js.call(hooks, "buildDelegationStrategy", &[js.get(&options, "delegationMode")?])?;
            Ok(js.undefined())
        }
        Some("progressive") => js.call(hooks, "progressiveTeamTools", &[options]),
        _ => js.call(hooks, "managedLeadInstructions", &[options]),
    }
}

pub(super) fn close_effect<J: Js>(js: J, data: &J::Value, name: &J::Value) -> JsResult<J> {
    let host = js.get(data, "host")?;
    let target = js.get(data, "target")?;
    match js.text(name).as_deref() {
        Some("worker") => {
            let runtime = js.call(&host, "workerRuntime", &[target])?;
            js.set(data, "runtime", &runtime)?;
            js.opt_get(&runtime, "status")
        }
        Some("busy") => Ok(js.boolean(js.equal(&js.opt_call(&host, "workerBusy", &[target])?, &js.boolean(true)))),
        _ => js.get(&js.get(&js.get(data, "runtime")?, "session")?, "isRunning"),
    }
}
