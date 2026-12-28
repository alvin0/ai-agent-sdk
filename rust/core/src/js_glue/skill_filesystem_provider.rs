use super::{
    Js, JsResult, Type,
    callback::{bind_callback, call_value},
    promise::{Scope, promise},
};
use std::slice::from_ref;

mod plugin;

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let options = js.get(args, "0")?;
    match method {
        "skillFilesystemProvider" => provider(js, options, hooks),
        "skillFilesystemDiscover" => discover(js, options, hooks),
        "skillFilesystemPlugin" => plugin::create(js, options, hooks),
        _ => Err(js.error("TypeError", "Unknown filesystem skill provider operation")),
    }
}

fn root_options<J: Js>(js: J, roots: J::Value) -> JsResult<J> {
    if !js.is_array(&roots)? {
        return Ok(roots);
    }
    let mut result = Vec::new();
    for root in js.elements(&roots)? {
        if js.type_of(&root) == Type::Object && !js.nullish(&root) {
            let [path, source] = js.read_slots(&root, ["path", "source"])?;
            result.push(js.record_static(&[("path", path), ("source", source)])?);
        } else {
            result.push(root);
        }
    }
    js.array(&result)
}

fn provider<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let input = js.object()?;
    for key in [
        "id",
        "cwd",
        "maxCandidates",
        "maxRootEntries",
        "includeProjectAgents",
        "includeProjectDsh",
        "includeUserAgents",
    ] {
        js.set_static(&input, key, &js.get_static(&options, key)?)?;
    }
    js.set_static(&input, "roots", &root_options(js, js.get_static(&options, "roots")?)?)?;
    let config = js.call(&hooks, "policy", &[js.string("config"), input.clone()])?;
    let id = js.get(&config, "id")?;
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("options", options),
        ("input", input),
        ("config", config),
        ("id", id.clone()),
        ("issued", js.new_instance("WeakSet", &[])?),
    ])?;
    let list = bind_callback(js, &state, move |[state, lookup, _]| {
        promise(js, |scope| async move { list(js, &scope, &state, &lookup).await })
    })?;
    let load = bind_callback(js, &state, move |[state, candidate, lookup]| {
        promise(js, |scope| async move {
            let input = candidate_input(js, &state, &candidate)?;
            let signal = js.get(&lookup, "signal")?;
            call_value(js, &scope, "skillFs.load", || run(js, &state, "load", (input, signal))).await
        })
    })?;
    let read = bind_resource(js, &state)?;
    let definition = js.record(&[
        ("kind", js.string("skill-provider")),
        ("id", id),
        ("list", list),
        ("load", load),
        ("readResource", read),
    ])?;
    js.call(&hooks, "defineSkillProvider", &[definition])
}

fn bind_resource<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let function = super::callback::callback_with(js, state, move |js, state, args| {
        let candidate = args.first().cloned().unwrap_or_else(|| js.undefined());
        let resource = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        let lookup = args.get(2).cloned().unwrap_or_else(|| js.undefined());
        promise(js, |scope| async move {
            let input = candidate_input(js, &state, &candidate)?;
            js.set(&input, "resource", &resource)?;
            let signal = js.get(&lookup, "signal")?;
            let result = call_value(js, &scope, "skillFs.resource", || {
                run(js, &state, "resource", (input, signal))
            })
            .await?;
            Ok(if js.nullish(&result) { js.undefined() } else { result })
        })
    })?;
    Ok(function)
}

async fn list<J: Js>(js: J, scope: &Scope<J>, state: &J::Value, lookup: &J::Value) -> JsResult<J> {
    let mut cwd = js.get(lookup, "cwd")?;
    if js.nullish(&cwd) {
        cwd = js.get(&js.get(state, "options")?, "cwd")?;
    }
    let hooks = js.get(state, "hooks")?;
    let process = js.get(&hooks, "process")?;
    if js.nullish(&cwd) {
        cwd = js.call(&process, "cwd", &[])?;
    }
    let windows = js.equal(&js.get(&process, "platform")?, &js.string("win32"));
    let input = js.record(&[
        ("options", js.get(state, "input")?),
        ("config", js.get(state, "config")?),
        ("cwd", cwd),
        ("windows", js.boolean(windows)),
        ("allowed", js.get(lookup, "allowedSkillIds")?),
    ])?;
    let signal = js.get(lookup, "signal")?;
    let candidates = call_value(js, scope, "skillFs.list", || run(js, state, "list", (input, signal))).await?;
    let issued = js.get(state, "issued")?;
    for candidate in js.elements(&candidates)? {
        freeze_tree(js, &candidate)?;
        js.call(&issued, "add", &[candidate])?;
    }
    freeze(js, &candidates)
}

fn run<J: Js>(js: J, state: &J::Value, action: &str, (input, signal): (J::Value, J::Value)) -> JsResult<J> {
    js.call(
        &js.get(state, "hooks")?,
        "run",
        &[js.string(action), input, js.get(state, "options")?, signal],
    )
}

fn candidate_input<J: Js>(js: J, state: &J::Value, candidate: &J::Value) -> JsResult<J> {
    let issued = js.get(state, "issued")?;
    let id = js.get(state, "id")?;
    if !js.truthy(&js.call(&issued, "has", from_ref(candidate))?) {
        let id = js.text(&id).unwrap_or_default();
        return Err(js.error(
            "TypeError",
            &format!("skill provider '{id}' received a candidate it did not issue"),
        ));
    }
    js.record(&[
        ("id", js.get(candidate, "id")?),
        ("locator", js.get(candidate, "locator")?),
        ("source", js.get(candidate, "source")?),
        ("provider", id),
    ])
}

fn freeze<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", from_ref(value))
}

fn freeze_tree<J: Js>(js: J, value: &J::Value) -> JsResult<J, ()> {
    if js.type_of(value) == Type::Object && !js.nullish(value) {
        for child in js.elements(&js.call(&js.global_value("Object")?, "values", from_ref(value))?)? {
            freeze_tree(js, &child)?;
        }
        freeze(js, value)?;
    }
    Ok(())
}

fn discover<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let provider = provider(js, options.clone(), hooks.clone())?;
        let candidates = call_value(js, &scope, "skillFs.discover", || {
            js.call(&provider, "list", from_ref(&options))
        })
        .await?;
        let mut definitions = Vec::new();
        for candidate in js.elements(&candidates)? {
            let definition = call_value(js, &scope, "skillFs.discover.load", || {
                js.call(&provider, "load", &[candidate, options.clone()])
            })
            .await?;
            if !js.is_undefined(&definition) {
                definitions.push(js.call(&hooks, "defineSkill", &[definition])?);
            }
        }
        freeze(js, &js.array(&definitions)?)
    })
}
