use super::{
    Js, JsResult,
    callback::{bind_callback, call_sync, call_value},
    promise::promise,
};
use std::slice::from_ref;

mod host;

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let input = js.get(args, "0")?;
    match method {
        "instructionsConfig" => config(js, &hooks, input, js.get(args, "1")?),
        "instructionsDedupe" | "instructionsRender" => render(js, method, &hooks, (input, js.get(args, "1")?)),
        "instructionsSection" => section(js, input, hooks),
        "instructionsTask" | "instructionsPolicy" => host::dispatch(js, method, args, hooks),
        _ => Err(js.error("TypeError", "Unknown instructions-node operation")),
    }
}

fn policy<J: Js>(js: J, hooks: &J::Value, action: &str, input: J::Value) -> JsResult<J> {
    call_sync(js, action, || js.call(hooks, "policy", &[js.string(action), input]))
}

fn freeze<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", from_ref(value))
}

fn config<J: Js>(js: J, hooks: &J::Value, options: J::Value, cwd: J::Value) -> JsResult<J> {
    let path = js.get(&options, "filePathFromTouch")?;
    let path = if js.is_undefined(&path) {
        js.get(hooks, "defaultFilePathFromTouch")?
    } else {
        path
    };
    let limit = js.get(&options, "onNestedLimit")?;
    let values = js.object()?;
    for key in [
        "id",
        "cwd",
        "globalFile",
        "projectRootMarkers",
        "fileNames",
        "perDirectory",
        "maxBytes",
        "maxFileBytes",
        "nested",
        "maxNestedDirs",
        "maxTrackedScopes",
        "intro",
        "retractionText",
    ] {
        js.set_static(&values, key, &js.get_static(&options, key)?)?;
    }
    let config = policy(js, hooks, "options", js.record(&[("options", values), ("cwd", cwd)])?)?;
    for key in ["fileNames", "projectRootMarkers"] {
        freeze(js, &js.get(&config, key)?)?;
    }
    js.set(&config, "globalFile", &js.get(&config, "globalFile")?)?;
    js.set(&config, "filePathFromTouch", &path)?;
    js.set(&config, "onNestedLimit", &limit)?;
    freeze(js, &config)
}

fn original_items<J: Js>(js: J, indices: &J::Value, files: &J::Value) -> JsResult<J> {
    let items = js
        .elements(indices)?
        .iter()
        .map(|index| js.call(&js.global_value("Reflect")?, "get", &[files.clone(), index.clone()]))
        .collect::<JsResult<J, Vec<_>>>()?;
    js.array(&items)
}

fn render<J: Js>(js: J, method: &str, hooks: &J::Value, (files, config): (J::Value, J::Value)) -> JsResult<J> {
    if method == "instructionsDedupe" {
        let indices = policy(js, hooks, "dedupe", js.record(&[("files", files.clone())])?)?;
        return original_items(js, &indices, &files);
    }
    let input = js.record(&[("files", files.clone()), ("config", config)])?;
    let result = policy(js, hooks, "render", input)?;
    if js.nullish(&result) {
        return Ok(js.undefined());
    }
    for key in ["included", "omitted"] {
        let values = original_items(js, &js.get(&result, key)?, &files)?;
        js.set(&result, key, &freeze(js, &values)?)?;
    }
    Ok(result)
}

fn section<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let process = js.get(&hooks, "process")?;
    let cwd = js.call(&process, "cwd", &[])?;
    let config = config(js, &hooks, options.clone(), cwd)?;
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("options", options),
        ("config", config.clone()),
        ("scopes", js.array(&[])?),
        ("nextId", js.number(0.0)),
    ])?;
    let resolve = bind_callback(js, &state, move |[state, query, _]| {
        promise(js, |scope| async move {
            let signal = js.get(&query, "signal")?;
            let scope_key = js.get(&query, "scope")?;
            let touches = js.get(&query, "touches")?;
            let hooks = js.get(&state, "hooks")?;
            let config = js.get(&state, "config")?;
            let entry = track(js, &state, &scope_key, touches)?;
            let input = js.record(&[("dirs", js.get(&entry, "dirs")?), ("config", config)])?;
            let result = call_value(js, &scope, "instructions.resolve", || {
                js.call(&hooks, "run", &[js.string("resolve"), input, signal])
            })
            .await?;
            let completed = policy(
                js,
                &hooks,
                "complete",
                js.record(&[
                    ("scopes", js.get(&state, "scopes")?),
                    ("scope", scope_key),
                    ("id", js.get(&entry, "id")?),
                    ("loaded", js.get(&result, "loaded")?),
                ])?,
            )?;
            js.set(&state, "scopes", &js.get(&completed, "scopes")?)?;
            let value = js.get(&result, "state")?;
            Ok(if js.nullish(&value) { js.undefined() } else { value })
        })
    })?;
    let definition = js.record(&[
        ("id", js.get(&config, "id")?),
        ("retractionText", js.get(&config, "retractionText")?),
        ("resolve", resolve),
    ])?;
    let section = js.call(&hooks, "defineContextSection", &[definition])?;
    let loaded = bind_callback(js, &state, move |[state, scope, _]| {
        let hooks = js.get(&state, "hooks")?;
        let input = js.record(&[("scope", scope), ("scopes", js.get(&state, "scopes")?)])?;
        freeze(js, &policy(js, &hooks, "loaded", input)?)
    })?;
    let result = js.object()?;
    js.spread(&result, section)?;
    js.set(&result, "loadedPaths", &loaded)?;
    freeze(js, &result)
}

fn track<J: Js>(js: J, state: &J::Value, scope: &J::Value, touches: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let config = js.get(state, "config")?;
    let max = js.get(&config, "maxTrackedScopes")?;
    let id = js.get(state, "nextId")?;
    let next = js.numeric(&id).unwrap_or_default() + 1.0;
    js.set(state, "nextId", &js.number(next))?;
    let input = js.record(&[
        ("scopes", js.get(state, "scopes")?),
        ("scope", scope.clone()),
        ("id", id),
        ("maxTrackedScopes", max),
    ])?;
    let started = policy(js, &hooks, "begin", input)?;
    js.set(state, "scopes", &js.get(&started, "scopes")?)?;
    let custom = js.get(&js.get(state, "options")?, "filePathFromTouch")?;
    let input = js.record(&[
        ("config", config.clone()),
        ("entry", js.get(&started, "entry")?),
        ("touches", touches),
        ("custom", js.boolean(!js.is_undefined(&custom))),
    ])?;
    let callback = bind_callback(js, &config, move |[config, kind, payload]| {
        if js.equal(&kind, &js.string("touch")) {
            js.call(&config, "filePathFromTouch", &[payload])
        } else {
            js.opt_call(&config, "onNestedLimit", &[payload])
        }
    })?;
    let entry = call_sync(js, "instructions.track", || {
        js.call(&hooks, "policy", &[js.string("track"), input, callback])
    })?;
    let id = js.get(&entry, "id")?;
    for slot in js.elements(&js.get(state, "scopes")?)? {
        if js.equal(&js.get(&slot, "id")?, &id) {
            js.call(&js.global_value("Object")?, "assign", &[slot, entry.clone()])?;
            break;
        }
    }
    Ok(entry)
}
