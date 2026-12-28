use super::{freeze, policy};
use crate::js_glue::{Js, JsResult, sync_policy::overlay};
use serde_json::{Value, json};

pub(in crate::js_glue) fn factory<J: Js>(js: J, states: J::Value) -> JsResult<J> {
    let execution = js.new_instance("WeakMap", &[])?;
    let configuration = js.new_instance("WeakMap", &[])?;
    js.function(move |[method, session, args]| {
        let method = js.text(&method).unwrap_or_default();
        match method.as_str() {
            "attach" => {
                let settings = js.get_static(&args, "2")?;
                let captured = js.record_static(&[
                    ("compact", js.get_static(&settings, "compact")?),
                    ("onConfigure", js.get_static(&settings, "onConfigure")?),
                ])?;
                let state = js.array(&[js.get_static(&args, "0")?, js.get_static(&args, "1")?, captured])?;
                js.call_static(&execution, "set", &[session, state])?;
                Ok(js.undefined())
            }
            "configuration" => js.call_static(&configuration, "get", &[session]),
            "release" => {
                let config = js.call_static(&configuration, "get", std::slice::from_ref(&session))?;
                if !js.is_undefined(&config) {
                    let result = js.record_static(&[
                        ("provider", js.get_static(&config, "provider")?),
                        ("model", js.get_static(&config, "model")?),
                    ])?;
                    optional(js, &result, js.get_static(&config, "memoryBindingId")?)?;
                    js.call_static(&configuration, "set", &[session, freeze(js, result)?])?;
                }
                Ok(js.undefined())
            }
            _ => {
                let state = js.call_static(&execution, "get", std::slice::from_ref(&session))?;
                let callback = callback(js, &state, &method)?;
                if method == "configure" {
                    let open = js.call_static(&states, "get", std::slice::from_ref(&session))?;
                    let config = configured(js, args, &open)?;
                    js.call_static(&configuration, "set", &[session, config])?;
                    js.invoke(&callback, &js.undefined(), &[])
                } else {
                    js.invoke(&callback, &js.undefined(), &js.elements(&args)?)
                }
            }
        }
    })
}

fn configured<J: Js>(js: J, args: J::Value, open: &J::Value) -> JsResult<J> {
    let binding_id = js.opt_get_static(&js.get_static(&args, "memory")?, "bindingId")?;
    let result = overlay(js, args)?;
    if !js.is_undefined(open) {
        // A resumed session can be saved again before a run gives its engine the store.
        optional(js, open, binding_id.clone())?;
    }
    optional(js, &result, binding_id)?;
    freeze(js, result)
}

fn callback<J: Js>(js: J, state: &J::Value, method: &str) -> JsResult<J> {
    let callback = match method {
        "stream" => js.opt_get_static(state, "0")?,
        "pending" => js.opt_get_static(state, "1")?,
        "compact" => js.opt_get_static(&js.opt_get_static(state, "2")?, "compact")?,
        _ => js.opt_get_static(&js.opt_get_static(state, "2")?, "onConfigure")?,
    };
    policy(
        js,
        "sessionRuntimeBinding",
        &json!({"available": !js.is_undefined(&callback)}),
        |_, _| Ok(Value::Null),
    )?;
    Ok(callback)
}

fn optional<J: Js>(js: J, result: &J::Value, value: J::Value) -> JsResult<J, ()> {
    if !js.is_undefined(&value) {
        js.set_static(result, "memoryBindingId", &value)?;
    }
    Ok(())
}
