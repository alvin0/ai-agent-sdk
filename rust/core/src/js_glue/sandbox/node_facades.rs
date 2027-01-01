use super::{Js, JsResult, freeze, freeze_json, text};
use crate::{
    js_glue::{number_or, sync_policy},
    sandbox::node,
};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    match method {
        "checkSandboxDependencies" => diagnose(js, args, hooks),
        "sandboxUnavailableReason" => unavailable(js, args),
        "confinedEnv" => environment(js, js.get(args, "0")?, js.get(args, "1")?, hooks),
        "sandboxEnv" => {
            let result = policy(js, "node.env", vec![js.get(args, "0")?, js.get(args, "1")?])?;
            freeze(js, result)
        }
        "insideSandbox" => {
            let marker = js.get(&js.get(args, "0")?, node::ENV_MARKER)?;
            policy(js, "node.inside", vec![marker])
        }
        "sandboxSpawnOptions" => spawn_options(js, args, hooks),
        "sandboxChildStarted" => child_started(js, args),
        _ => Err(js.error("TypeError", "Unknown sandbox-node facade operation")),
    }
}

fn diagnose<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let workspace = js.get(args, "0")?;
    let platform = text(js, args, "1")?;
    let timeout = number_or(js, js.get(args, "2")?, 5_000.0);
    let report = node::doctor::diagnose(&platform, |candidate| {
        Ok(js.truthy(&js.call(
            hooks,
            "probeRunner",
            &[js.string(candidate), workspace.clone(), timeout.clone()],
        )?))
    })?;
    freeze_json(js, &report)
}

fn unavailable<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let report = js.get(args, "0")?;
    if js.numeric(&js.get(&js.get(&report, "errors")?, "length")?) == Some(0.0) {
        return Ok(js.undefined());
    }
    js.call(&js.get(&report, "errors")?, "join", &[js.string("; ")])
}

pub(super) fn policy<J: Js>(js: J, method: &str, args: Vec<J::Value>) -> JsResult<J> {
    let facts = sync_policy::encode(js, js.array(&args)?)?;
    let array = facts.as_array().map_or(&[][..], Vec::as_slice);
    let result = node::call(method, array).map_err(|error| js.error("Error", &error))?;
    sync_policy::decode(js, result)
}

fn allow_names<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let allow = js.get(options, "allow")?;
    if js.nullish(&allow) {
        return Ok(allow);
    }
    let mut names = Vec::new();
    crate::js_glue::iterable::for_each(js, &allow, |name| {
        names.push(name);
        Ok(())
    })?;
    js.array(&names)
}

fn environment<J: Js>(js: J, additions: J::Value, options: J::Value, hooks: &J::Value) -> JsResult<J> {
    let env = js.get(&options, "env")?;
    let env = if js.nullish(&env) {
        js.get(&js.get(hooks, "process")?, "env")?
    } else {
        env
    };
    let allow = allow_names(js, &options)?;
    let object = js.global_value("Object")?;
    let entries = js.call(&object, "entries", &[env])?;
    let names = js
        .elements(&entries)?
        .iter()
        .map(|entry| js.get(entry, "0"))
        .collect::<JsResult<J, Vec<_>>>()?;
    let keep = policy(
        js,
        "node.filterEnv",
        vec![js.array(&names)?, allow, js.get(&options, "inherit")?],
    )?;
    let result = js.object()?;
    for index in js.elements(&keep)? {
        let entry = js.call(&js.global_value("Reflect")?, "get", &[entries.clone(), index])?;
        let name = text(js, &entry, "0")?;
        let value = js.get(&entry, "1")?;
        if !js.is_undefined(&value) {
            js.set(&result, &name, &value)?;
        }
    }
    let output = js.object()?;
    js.spread(&output, result)?;
    js.spread(&output, additions)?;
    js.call(&object, "freeze", &[output])
}

fn spawn_options<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let confined = js.get(args, "0")?;
    let options = js.get(args, "1")?;
    let result = policy(js, "node.stdio", vec![options.clone(), js.get(&confined, "statusFd")?])?;
    js.call(&js.global_value("Object")?, "freeze", &[js.get(&result, "stdio")?])?;
    let env = environment(js, js.get(&confined, "env")?, options, hooks)?;
    js.set(&result, "env", &env)?;
    js.call(&js.global_value("Object")?, "freeze", from_ref(&result))
}

fn child_started<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let confined = js.get(args, "0")?;
    if js.is_undefined(&js.get(&confined, "statusFd")?) {
        return Ok(js.undefined());
    }
    let output = js.get(args, "1")?;
    let raw = if js.type_of(&output) == crate::js_glue::Type::String {
        output
    } else {
        let status = js.get(&confined, "statusFd")?;
        if js.nullish(&output) {
            let kind = if js.is_undefined(&output) { "undefined" } else { "null" };
            let fd = js.numeric(&status).unwrap_or_default();
            return Err(js.error(
                "TypeError",
                &format!("Cannot read properties of {kind} (reading '{fd}')"),
            ));
        }
        let boxed = js.invoke(&js.global_value("Object")?, &js.undefined(), &[output])?;
        js.call(&js.global_value("Reflect")?, "get", &[boxed, status])?
    };
    let raw = js.opt_call(&raw, "toString", &[])?;
    let result = policy(js, "node.childStarted", vec![raw])?;
    Ok(if js.nullish(&result) { js.undefined() } else { result })
}
