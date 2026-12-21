//! `DeliveryStaging`: each exporter's optional `stage` hook runs for a prepared item while the
//! staging lease is open; failures go to the owner's `onFailure`.

use super::super::{Js, JsResult, callback::bind_callback};

/// Sets `onFailure`, the lease `state` and the captured exporter `hooks`, in that order.
pub(super) fn init<J: Js>(js: J, instance: &J::Value, params: Vec<J::Value>, hooks: &J::Value) -> JsResult<J> {
    let mut params = params.into_iter();
    let registrations = params.next().unwrap_or_else(|| js.undefined());
    let on_failure = params.next().unwrap_or_else(|| js.undefined());
    js.set(instance, "onFailure", &on_failure)?;
    let runtime = js.call(hooks, "requireCompositionRuntime", &[])?;
    js.set(
        instance,
        "state",
        &js.construct(&js.get(&runtime, "RuntimeLeaseState")?, &[])?,
    )?;
    js.set(instance, "hooks", &js.undefined())?;
    let capture = bind_callback(js, hooks, move |[hooks, registration, _]| {
        let exporter = js.get(&registration, "exporter")?;
        let invoke = js.call(&hooks, "capturedOptionalMethod", &[exporter, js.string("stage")])?;
        let required = js.equal(&js.get(&registration, "requirement")?, &js.string("required"));
        js.record(&[("invoke", invoke), ("required", js.boolean(required))])
    })?;
    js.set(instance, "hooks", &js.call(&registrations, "map", &[capture])?)?;
    Ok(js.undefined())
}

/// `compositionPolicy('deliveryStage', this.hooks.length, effect, () => new DeliveryDataError())`.
pub(super) fn stage<J: Js>(js: J, instance: &J::Value, params: Vec<J::Value>, hooks: &J::Value) -> JsResult<J> {
    let item = params.into_iter().next().unwrap_or_else(|| js.undefined());
    let count = js.get(&js.get(instance, "hooks")?, "length")?;
    let state = js.record(&[("instance", instance.clone()), ("item", item), ("hooks", hooks.clone())])?;
    let effect = bind_callback(js, &state, move |[state, kind, input]| {
        stage_effect(js, &state, js.text(&kind).as_deref(), input)
    })?;
    let rehydrate = bind_callback(js, hooks, move |[hooks, _, _]| {
        js.construct(&js.get(&hooks, "DeliveryDataError")?, &[])
    })?;
    js.call(
        hooks,
        "compositionPolicy",
        &[js.string("deliveryStage"), count, effect, rehydrate],
    )?;
    Ok(js.undefined())
}

fn stage_effect<J: Js>(js: J, state: &J::Value, kind: Option<&str>, input: J::Value) -> JsResult<J> {
    let instance = js.get(state, "instance")?;
    let item = js.get(state, "item")?;
    let hooks = js.get(state, "hooks")?;
    match kind {
        Some("open") => js.call(&js.get(&instance, "state")?, "isOpen", &[]),
        Some("prepared") => {
            let event = js.call(&hooks, "isPreparedEvent", std::slice::from_ref(&item))?;
            if js.truthy(&event) {
                Ok(event)
            } else {
                js.call(&hooks, "isPreparedTerminal", &[item])
            }
        }
        _ => {
            let key = js
                .text(&js.global_call("String", std::slice::from_ref(&input))?)
                .unwrap_or_default();
            let hook = js.get(&js.get(&instance, "hooks")?, &key)?;
            let run = js.record(&[("hook", hook.clone()), ("item", item)])?;
            let invoke = bind_callback(js, &run, move |[run, _, _]| {
                js.opt_call(&js.get(&run, "hook")?, "invoke", &[js.get(&run, "item")?])
            })?;
            let facts = js.array(&[input, js.get(&hook, "required")?])?;
            let open = bind_callback(js, &instance, move |[instance, _, _]| {
                js.call(&js.get(&instance, "state")?, "isOpen", &[])
            })?;
            let failed = bind_callback(js, &instance, move |[instance, failure, _]| {
                js.call(&instance, "onFailure", &[failure])
            })?;
            js.call(&hooks, "observeStaging", &[invoke, facts, open, failed])
        }
    }
}
