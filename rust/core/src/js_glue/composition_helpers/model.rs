//! Model target capture and resolution against a provider selection, and the frozen provider
//! topology rows a runtime owner publishes.

use super::super::{Js, JsResult, callback::bind_callback};
use super::{freeze, hook, policy};

/// `{ provider, id? }` read from own data; route-only targets omit the model id.
pub(super) fn capture_target<J: Js>(js: J, hooks: &J::Value, value: J::Value, route_only: J::Value) -> JsResult<J> {
    let input = hook(js, hooks, "objectValue", &[value])?;
    let state = js.record(&[("hooks", hooks.clone()), ("input", input)])?;
    let effect = bind_callback(js, &state, move |[state, kind, _]| {
        target_fact(js, &state, js.text(&kind).as_deref())
    })?;
    let target = policy(js, hooks, ("captureModelTarget", route_only), (effect, None))?;
    freeze(js, target)
}

fn target_fact<J: Js>(js: J, state: &J::Value, kind: Option<&str>) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let input = js.get(state, "input")?;
    let scalar = js.get(&hooks, "scalar")?;
    match kind {
        Some("keys") => {
            let keys = js.call(&js.global_value("Reflect")?, "ownKeys", &[input])?;
            js.call(&keys, "map", &[scalar])
        }
        Some("provider") => {
            let provider = hook(js, &hooks, "ownData", &[input, js.string("provider")])?;
            hook(js, &hooks, "scalar", &[provider])
        }
        _ => {
            let descriptor = js.call(
                &js.global_value("Object")?,
                "getOwnPropertyDescriptor",
                &[input, js.string("id")],
            )?;
            if js.is_undefined(&descriptor) {
                return Ok(js.null());
            }
            if !js.has(&descriptor, "value")? {
                return Err(js.error("TypeError", "Model ID must be data"));
            }
            let id = hook(js, &hooks, "scalar", &[js.get(&descriptor, "value")?])?;
            Ok(if js.nullish(&id) { js.boolean(false) } else { id })
        }
    }
}

/// The agent's model: the selection default, or the given route target checked against it.
pub(super) fn resolve<J: Js>(js: J, hooks: &J::Value, selection: J::Value, input: J::Value) -> JsResult<J> {
    hook(js, hooks, "requireCompositionRuntime", &[])?;
    let target = if js.is_undefined(&input) {
        js.undefined()
    } else {
        match capture_target(js, hooks, input, js.boolean(true)) {
            Ok(target) => target,
            Err(error) => {
                js.caught(error)?;
                let code = js.get(&js.get(hooks, "MODEL_BINDING_ERROR_CODES")?, "INVALID")?;
                let message = js.string(crate::run_engine::agent::Error::INVALID_TARGET);
                return Err(js.throw(js.construct(&js.get(hooks, "AgentSdkError")?, &[message, code])?));
            }
        }
    };
    let request = js.object()?;
    js.spread(&request, selection)?;
    js.set(&request, "target", &target)?;
    let effect = js.function(move |[_, value, _]| js.call(&js.global_value("JSON")?, "stringify", &[value]))?;
    let rehydrate = bind_callback(js, hooks, move |[hooks, fault, _]| {
        let error = js.get(&hooks, "AgentSdkError")?;
        js.construct(&error, &[js.get(&fault, "message")?, js.get(&fault, "code")?])
    })?;
    let resolved = policy(js, hooks, ("resolveModelTarget", request), (effect, Some(rehydrate)))?;
    freeze(js, resolved)
}

/// Provider rows with their default models, each frozen.
pub(super) fn topology<J: Js>(js: J, hooks: &J::Value, selection: &J::Value) -> JsResult<J> {
    let providers = js.get(selection, "providers")?;
    let rows = hook(
        js,
        hooks,
        "compositionPolicy",
        &[js.string("providerTopology"), providers],
    )?;
    for row in js.elements(&rows)? {
        let model = js.get(&row, "defaultModel")?;
        if !js.is_undefined(&model) {
            freeze(js, js.get(&row, "defaultModel")?)?;
        }
        freeze(js, row)?;
    }
    freeze(js, rows)
}
