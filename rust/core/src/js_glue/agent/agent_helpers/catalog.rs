//! The combined tool catalog: base tools in policy order followed by mode controls, and the mode
//! control catalog composed for a run or for schema estimation.

use super::super::super::{Js, JsResult, callback::bind_callback};
use super::{hook, policy};

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let at = |index: &str| js.get(args, index);
    let first = at("1")?;
    match action {
        "init" => init(js, hooks, &first, [at("2")?, at("3")?]),
        "get" => get(js, &first, at("2")?),
        "has" => {
            let found = js.call(&first, "get", &[at("2")?])?;
            Ok(js.boolean(!js.is_undefined(&found)))
        }
        "names" => names(js, hooks, &first),
        "schemas" => schemas(js, hooks, &first),
        "executionMode" => execution_mode(js, hooks, &first, [at("2")?, at("3")?]),
        "build" => build(js, hooks, [first, at("2")?, at("3")?, at("4")?]),
        "deepState" => deep_state(js),
        "compaction" => {
            let emit = js.function(move |_| js.call(&js.global_value("Promise")?, "resolve", &[]))?;
            build(js, hooks, [first, deep_state(js)?, emit, js.undefined()])
        }
        _ => Err(js.error("TypeError", "Unknown mode catalog command")),
    }
}

/// Registers each addition through `modeCatalogRegister`, which checks names against the base.
fn init<J: Js>(js: J, hooks: &J::Value, this: &J::Value, [base, additions]: [J::Value; 2]) -> JsResult<J> {
    js.set(this, "definitions", &js.new_instance("Map", &[])?)?;
    js.set(this, "base", &base)?;
    let items = js.array(&js.elements(&additions)?)?;
    let state = js.record(&[
        ("this", this.clone()),
        ("base", base.clone()),
        ("items", items),
        ("next", js.number(0.0)),
        ("current", js.undefined()),
    ])?;
    let effect = bind_callback(js, &state, move |[state, kind, payload]| {
        match js.text(&kind).as_deref() {
            Some("advance") => {
                let next = js.numeric(&js.get(&state, "next")?).unwrap_or_default();
                let items = js.get(&state, "items")?;
                if next >= js.numeric(&js.get(&items, "length")?).unwrap_or_default() {
                    return Ok(js.boolean(false));
                }
                js.set(&state, "current", &js.get(&items, &next.to_string())?)?;
                js.set(&state, "next", &js.number(next + 1.0))?;
                Ok(js.boolean(true))
            }
            Some("name") => js.get(&js.get(&state, "current")?, "name"),
            Some("baseHas") => js.opt_call(&js.get(&state, "base")?, "has", &[payload]),
            _ => {
                let definitions = js.get(&js.get(&state, "this")?, "definitions")?;
                js.call(&definitions, "set", &[payload, js.get(&state, "current")?])?;
                Ok(js.undefined())
            }
        }
    })?;
    policy(
        js,
        hooks,
        ("modeCatalogRegister", js.boolean(!js.is_undefined(&base))),
        Some(effect),
    )?;
    Ok(js.undefined())
}

fn get<J: Js>(js: J, this: &J::Value, name: J::Value) -> JsResult<J> {
    let own = js.call(&js.get(this, "definitions")?, "get", std::slice::from_ref(&name))?;
    if !js.nullish(&own) {
        return Ok(own);
    }
    js.opt_call(&js.get(this, "base")?, "get", &[name])
}

fn keys<J: Js>(js: J, this: &J::Value, method: &str) -> JsResult<J, Vec<J::Value>> {
    let iterator = js.call(&js.get(this, "definitions")?, method, &[])?;
    js.elements(&js.call(&js.global_value("Array")?, "from", &[iterator])?)
}

/// `this.base?.[method]() ?? []`.
fn base_items<J: Js>(js: J, this: &J::Value, method: &'static str) -> JsResult<J, Vec<J::Value>> {
    let items = js.opt_call(&js.get(this, "base")?, method, &[])?;
    if js.nullish(&items) {
        Ok(Vec::new())
    } else {
        js.elements(&items)
    }
}

/// Base items reordered by `modeCatalogOrder` around the control names.
fn base_order<J: Js>(
    js: J,
    hooks: &J::Value,
    this: &J::Value,
    (items, named): (Vec<J::Value>, bool),
) -> JsResult<J, Vec<J::Value>> {
    let names = if named {
        items
            .iter()
            .map(|item| js.get(item, "name"))
            .collect::<Result<Vec<_>, _>>()?
    } else {
        items.clone()
    };
    let input = js.record(&[
        ("base", js.array(&names)?),
        ("controls", js.array(&keys(js, this, "keys")?)?),
    ])?;
    let slots = policy(js, hooks, ("modeCatalogOrder", input), None)?;
    js.elements(&slots)?
        .iter()
        .map(|slot| {
            let slot = js.numeric(slot).unwrap_or(f64::NAN);
            items
                .iter()
                .enumerate()
                .find(|(index, _)| *index as f64 == slot)
                .map(|(_, item)| item.clone())
                .ok_or_else(|| js.error("TypeError", "Cannot read properties of undefined (reading 'item')"))
        })
        .collect()
}

fn names<J: Js>(js: J, hooks: &J::Value, this: &J::Value) -> JsResult<J> {
    let mut names = base_order(js, hooks, this, (base_items(js, this, "names")?, false))?;
    names.extend(keys(js, this, "keys")?);
    js.array(&names)
}

fn schemas<J: Js>(js: J, hooks: &J::Value, this: &J::Value) -> JsResult<J> {
    let mut additions = Vec::new();
    for definition in keys(js, this, "values")? {
        let (name, description) = (js.get(&definition, "name")?, js.get(&definition, "description")?);
        let parameters = js.global_call("structuredClone", &[js.get(&definition, "parameters")?])?;
        additions.push(js.record(&[("name", name), ("description", description), ("parameters", parameters)])?);
    }
    let mut schemas = base_order(js, hooks, this, (base_items(js, this, "schemas")?, true))?;
    schemas.extend(additions);
    js.array(&schemas)
}

/// Parallel only when the definition says the call is concurrency safe; a throwing check stays exclusive.
fn execution_mode<J: Js>(js: J, hooks: &J::Value, this: &J::Value, [name, args]: [J::Value; 2]) -> JsResult<J> {
    let definition = js.call(this, "get", &[name])?;
    let safe = if js.nullish(&definition) {
        Ok(js.undefined())
    } else {
        js.opt_call(&definition, "isConcurrencySafe", &[args])
    };
    let safe = match safe {
        Ok(value) => js.equal(&value, &js.boolean(true)),
        Err(error) => {
            js.caught(error)?;
            false
        }
    };
    let parallel = hook(js, hooks, "toolPolicy", &[js.string("parallel"), js.boolean(safe)])?;
    Ok(js.string(if js.truthy(&parallel) { "parallel" } else { "exclusive" }))
}

/// The run's control tools: the spill reader, completion and user input, marked as controls.
fn build<J: Js>(js: J, hooks: &J::Value, [input, state, emit, run]: [J::Value; 4]) -> JsResult<J> {
    let mut read = Vec::new();
    for key in ["mode", "broker", "history", "tools", "spillStore"] {
        read.push(js.get(&input, key)?);
    }
    let [mode, broker, history, tools, spill] =
        <[J::Value; 5]>::try_from(read).map_err(|_| js.error("Error", "mode input"))?;
    let mut additions = Vec::new();
    if js.truthy(&spill) {
        additions.push(hook(js, hooks, "readSpillTool", &[spill])?);
    }
    if !js.equal(&mode, &js.string("basic")) {
        additions.push(hook(
            js,
            hooks,
            "completionTool",
            &[state.clone(), history, tools.clone()],
        )?);
        if js.truthy(&broker) {
            let (wait, accounting) = if js.nullish(&run) {
                (js.undefined(), js.undefined())
            } else {
                (js.get(&run, "waitMs")?, js.get(&run, "accounting")?)
            };
            let options = js.record(&[
                ("mode", mode),
                ("broker", broker),
                ("state", state),
                ("emit", emit),
                ("waitMs", wait),
                ("accounting", accounting),
            ])?;
            additions.push(hook(js, hooks, "userInputTool", &[options])?);
        }
    }
    if additions.is_empty() {
        return Ok(tools);
    }
    let marked = js.call(&js.array(&additions)?, "map", &[js.get(hooks, "markControl")?])?;
    hook(js, hooks, "combineTools", &[tools, marked])
}

pub(super) fn deep_state<J: Js>(js: J) -> JsResult<J> {
    let (undefined, no) = (js.undefined(), js.boolean(false));
    js.record(&[
        ("completion", undefined.clone()),
        ("userAborted", no.clone()),
        ("unverifiedAnswers", js.number(0.0)),
        ("completionInvalidated", undefined.clone()),
        ("draftAnswer", undefined.clone()),
        ("draftSeq", undefined),
        ("orphanMarkerNudged", no.clone()),
        ("markerCut", no.clone()),
        ("markerReply", no),
    ])
}
