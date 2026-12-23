//! Provider registry support: disposable registration handles, adapter info checks, retry
//! evidence for a registration, and runtime default capture.

use super::super::{
    Js, JsResult, Type,
    callback::{bind_callback, callback_with},
};

fn model_error<J: Js>(js: J, hooks: &J::Value, message: J::Value, code: &str) -> JsResult<J> {
    let code = js.get(&js.get_static(hooks, "REGISTRY_ERROR_CODES")?, code)?;
    js.construct(&js.get_static(hooks, "ModelError")?, &[message, code])
}

/// A callable handle that releases once; `replace` works only while the lease is open.
pub(super) fn handle<J: Js>(js: J, hooks: &J::Value, release: J::Value, replace: J::Value) -> JsResult<J> {
    let runtime = js.call_static(hooks, "requireRustRuntime", &[])?;
    let lease = js.construct(&js.get_static(&runtime, "RuntimeLeaseState")?, &[])?;
    let callbacks = js.record_static(&[("release", release), ("replace", replace)])?;
    let state = js.record_static(&[("hooks", hooks.clone()), ("lease", lease), ("callbacks", callbacks)])?;
    let handle = bind_callback(js, &state, move |[state, _, _]| {
        if !js.truthy(&js.call_static(&js.get_static(&state, "lease")?, "completeIfOpen", &[])?) {
            return Ok(js.undefined());
        }
        let current = js.get_static(&state, "callbacks")?;
        js.set_static(&state, "callbacks", &js.undefined())?;
        if !js.nullish(&current) {
            js.call_static(&current, "release", &[])?;
        }
        Ok(js.undefined())
    })?;
    let replace = bind_callback(js, &state, move |[state, providers, _]| {
        if js.truthy(&js.call_static(&js.get_static(&state, "lease")?, "isOpen", &[])?) {
            return js.call_static(&js.get_static(&state, "callbacks")?, "replace", &[providers]);
        }
        let message = js.string("a disposed adapter registration cannot replace its routes");
        Err(js.throw(model_error(
            js,
            &js.get_static(&state, "hooks")?,
            message,
            "REGISTRATION_DISPOSED",
        )?))
    })?;
    js.set_static(&handle, "replace", &replace)?;
    Ok(handle)
}

/// `registryAdapter` checks the adapter's id and name; faults become `INVALID_ADAPTER`.
pub(super) fn validate_adapter<J: Js>(js: J, hooks: &J::Value, provider: J::Value, info: J::Value) -> JsResult<J> {
    let effect = bind_callback(js, &info, move |[info, effect, _]| match js.text(&effect).as_deref() {
        Some("idIsString") => Ok(js.boolean(js.type_of(&js.get_static(&info, "id")?) == Type::String)),
        Some("id") => js.get_static(&info, "id"),
        Some("nameIsString") => Ok(js.boolean(js.type_of(&js.get_static(&info, "name")?) == Type::String)),
        Some("nameLength") => js.get_static(&js.get_static(&info, "name")?, "length"),
        _ => Err(js.error("TypeError", "facts[effect] is not a function")),
    })?;
    let rehydrate = bind_callback(js, hooks, move |[hooks, fault, _]| {
        model_error(js, &hooks, js.get_static(&fault, "message")?, "INVALID_ADAPTER")
    })?;
    js.call_static(
        hooks,
        "modelRuntimePolicy",
        &[js.string("registryAdapter"), provider, effect, rehydrate],
    )?;
    Ok(js.undefined())
}

/// Provider family, plugin id and a retryability check for a registration's failures.
pub(super) fn evidence<J: Js>(js: J, registration: J::Value) -> JsResult<J> {
    let evidence = js.object()?;
    for (field, key) in [("family", "providerFamily"), ("pluginId", "providerPluginId")] {
        if !js.is_undefined(&js.opt_get(&registration, field)?) {
            js.set(&evidence, key, &js.get(&registration, field)?)?;
        }
    }
    if !js.is_undefined(&registration) {
        let retryable = bind_callback(js, &registration, move |[registration, code, _]| {
            let policy = js.get_static(&registration, "retryPolicy")?;
            if js.equal(&js.get_static(&policy, "mode")?, &js.string("always")) {
                return Ok(js.boolean(true));
            }
            let codes = js.get_static(&js.get_static(&registration, "retryPolicy")?, "retryableCodes")?;
            js.call_static(&codes, "includes", &[code])
        })?;
        js.set_static(&evidence, "isRetryable", &retryable)?;
    }
    Ok(evidence)
}

pub(super) fn positive<J: Js>(js: J, hooks: &J::Value, value: J::Value, label: J::Value) -> JsResult<J> {
    let value = if js.type_of(&value) == Type::Number {
        value
    } else {
        js.null()
    };
    let input = js.record_static(&[("value", value), ("label", label)])?;
    js.call_static(hooks, "modelRuntimePolicy", &[js.string("registryPositive"), input])
}

/// `captureRuntimeDefaults(defaults, dispatch => modelRuntimePolicy('registryDefaults', null, dispatch))`.
pub(super) fn defaults<J: Js>(js: J, hooks: &J::Value, defaults: J::Value) -> JsResult<J> {
    let policy = callback_with(js, hooks, move |js, hooks, args| {
        let dispatch = args.first().cloned().unwrap_or_else(|| js.undefined());
        js.call_static(
            &hooks,
            "modelRuntimePolicy",
            &[js.string("registryDefaults"), js.null(), dispatch],
        )
    })?;
    js.call_static(hooks, "captureRuntimeDefaults", &[defaults, policy])
}
