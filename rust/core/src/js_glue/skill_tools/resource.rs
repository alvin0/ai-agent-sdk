use super::{Js, JsResult, Kind, find};
use crate::js_glue::{agent::overlay, callback::bind_callback};

pub(super) fn run<J: Js>(
    js: J,
    data: &J::Value,
    operation: Kind,
    (input, signal): (J::Value, J::Value),
) -> JsResult<J> {
    let id = js.get_static(&input, "skillId")?;
    let options = js.get_static(data, "options")?;
    let lookup = js.get_static(data, "lookup")?;
    let request = if operation == Kind::Read {
        request(js, &lookup, &signal)?
    } else {
        js.undefined()
    };
    let state = js.record(&[
        ("catalog", js.get_static(data, "catalog")?),
        ("id", id),
        ("lookup", lookup),
        ("signal", signal.clone()),
        ("request", request),
    ])?;
    let callbacks = js.record(&[
        (
            "skill.resourceState",
            bind_callback(js, &state, move |[state, _, _]| resource_state(js, &state))?,
        ),
        (
            "skill.resourcePaths",
            bind_callback(js, &state, move |[state, _, _]| paths(js, &state))?,
        ),
        (
            "skill.readResource",
            bind_callback(js, &state, move |[state, path, _]| read(js, &state, path))?,
        ),
    ])?;
    let payload = js.record(&[("operation", js.string(operation.operation()))])?;
    js.spread(&payload, input)?;
    js.define(&payload, "options", &options)?;
    let hooks = js.get_static(data, "hooks")?;
    js.call_static(
        &hooks,
        "agentTask",
        &[js.string("skillResource"), payload, callbacks, signal],
    )
}

fn request<J: Js>(js: J, lookup: &J::Value, signal: &J::Value) -> JsResult<J> {
    overlay(
        js,
        js.invoke(lookup, &js.undefined(), &[])?,
        &[("signal", signal.clone())],
    )
}

fn resource_state<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let catalog = js.get_static(state, "catalog")?;
    let id = js.get_static(state, "id")?;
    let item = find(js, &catalog, &id)?;
    let visible = super::visibility(js, &item)?;
    let invocable = visible.map_or_else(|| js.undefined(), |value| js.boolean(value));
    let activated = if Kind::requires_active(visible) {
        js.call_static(&catalog, "isActivated", &[id])?
    } else {
        js.undefined()
    };
    js.record(&[("invocable", invocable), ("activated", activated)])
}

fn paths<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let catalog = js.get_static(state, "catalog")?;
    let items = js.call_static(&catalog, "activatedResources", &[js.get_static(state, "id")?])?;
    if js.nullish(&items) {
        return Ok(js.undefined());
    }
    let mut scope = crate::js_glue::callback::CallbackScope::new(js);
    let get = scope.function(move |[item, _, _]| js.get_static(&item, "path"))?;
    let paths = js.call_static(&items, "map", &[get])?;
    if !js.is_undefined(&paths) {
        let request = request(js, &js.get_static(state, "lookup")?, &js.get_static(state, "signal")?)?;
        js.set(state, "request", &request)?;
    }
    Ok(paths)
}

fn read<J: Js>(js: J, state: &J::Value, path: J::Value) -> JsResult<J> {
    js.call_static(
        &js.get_static(state, "catalog")?,
        "readResource",
        &[js.get_static(state, "id")?, path, js.get_static(state, "request")?],
    )
}
