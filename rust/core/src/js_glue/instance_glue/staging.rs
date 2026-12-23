//! `DeliveryStaging`: each exporter's optional `stage` hook runs for a prepared item while the
//! staging lease is open; failures go to the owner's `onFailure`.

use super::super::{Js, JsResult, callback::bind_callback};

/// Sets `onFailure`, the lease `state` and the captured exporter `hooks`, in that order.
pub(super) fn init<J: Js>(js: J, instance: &J::Value, params: Vec<J::Value>, hooks: &J::Value) -> JsResult<J> {
    let mut params = params.into_iter();
    let registrations = params.next().unwrap_or_else(|| js.undefined());
    let on_failure = params.next().unwrap_or_else(|| js.undefined());
    js.set_static(instance, "onFailure", &on_failure)?;
    let runtime = js.call_static(hooks, "requireCompositionRuntime", &[])?;
    js.set_static(
        instance,
        "state",
        &js.construct(&js.get_static(&runtime, "RuntimeLeaseState")?, &[])?,
    )?;
    js.set_static(instance, "hooks", &js.undefined())?;
    let capture = bind_callback(js, hooks, move |[hooks, registration, _]| {
        let exporter = js.get_static(&registration, "exporter")?;
        let invoke = js.call_static(&hooks, "capturedOptionalMethod", &[exporter, js.string("stage")])?;
        let required = js.equal(&js.get_static(&registration, "requirement")?, &js.string("required"));
        js.record_static(&[("invoke", invoke), ("required", js.boolean(required))])
    })?;
    js.set_static(instance, "hooks", &js.call_static(&registrations, "map", &[capture])?)?;
    Ok(js.undefined())
}

/// `compositionPolicy('deliveryStage', this.hooks.length, effect, () => new DeliveryDataError())`.
pub(super) fn stage<J: Js>(js: J, instance: &J::Value, params: Vec<J::Value>, hooks: &J::Value) -> JsResult<J> {
    let item = params.into_iter().next().unwrap_or_else(|| js.undefined());
    let count = js.get_static(&js.get_static(instance, "hooks")?, "length")?;
    let state = js.record_static(&[("instance", instance.clone()), ("item", item), ("hooks", hooks.clone())])?;
    let effect = bind_callback(js, &state, move |[state, kind, input]| {
        stage_effect(js, &state, js.text(&kind).as_deref(), input)
    })?;
    let rehydrate = bind_callback(js, hooks, move |[hooks, _, _]| {
        js.construct(&js.get_static(&hooks, "DeliveryDataError")?, &[])
    })?;
    js.call_static(
        hooks,
        "compositionPolicy",
        &[js.string("deliveryStage"), count, effect, rehydrate],
    )?;
    Ok(js.undefined())
}

fn stage_effect<J: Js>(js: J, state: &J::Value, kind: Option<&str>, input: J::Value) -> JsResult<J> {
    let instance = js.get_static(state, "instance")?;
    let item = js.get_static(state, "item")?;
    let hooks = js.get_static(state, "hooks")?;
    match kind {
        Some("open") => js.call_static(&js.get_static(&instance, "state")?, "isOpen", &[]),
        Some("prepared") => {
            let event = js.call_static(&hooks, "isPreparedEvent", std::slice::from_ref(&item))?;
            if js.truthy(&event) {
                Ok(event)
            } else {
                js.call_static(&hooks, "isPreparedTerminal", &[item])
            }
        }
        _ => {
            let key = js
                .text(&js.global_call("String", std::slice::from_ref(&input))?)
                .unwrap_or_default();
            let hook = js.get(&js.get_static(&instance, "hooks")?, &key)?;
            let run = js.record_static(&[("hook", hook.clone()), ("item", item)])?;
            let invoke = bind_callback(js, &run, move |[run, _, _]| {
                js.opt_call(&js.get_static(&run, "hook")?, "invoke", &[js.get_static(&run, "item")?])
            })?;
            let facts = js.array(&[input, js.get_static(&hook, "required")?])?;
            let open = bind_callback(js, &instance, move |[instance, _, _]| {
                js.call_static(&js.get_static(&instance, "state")?, "isOpen", &[])
            })?;
            let failed = bind_callback(js, &instance, move |[instance, failure, _]| {
                js.call_static(&instance, "onFailure", &[failure])
            })?;
            js.call_static(&hooks, "observeStaging", &[invoke, facts, open, failed])
        }
    }
}
