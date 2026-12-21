use super::{freeze, policy};
use crate::js_glue::{Js, JsResult, sync_policy::overlay};
use serde_json::{Value, json};

pub(in crate::js_glue) fn factory<J: Js>(js: J) -> JsResult<J> {
    let execution = js.new_instance("WeakMap", &[])?;
    let configuration = js.new_instance("WeakMap", &[])?;
    js.function(move |[method, session, args]| {
        let method = js.text(&method).unwrap_or_default();
        match method.as_str() {
            "attach" => {
                let settings = js.get(&args, "2")?;
                let captured = js.record(&[
                    ("compact", js.get(&settings, "compact")?),
                    ("onConfigure", js.get(&settings, "onConfigure")?),
                ])?;
                let state = js.array(&[js.get(&args, "0")?, js.get(&args, "1")?, captured])?;
                js.call(&execution, "set", &[session, state])?;
                Ok(js.undefined())
            }
            "configuration" => js.call(&configuration, "get", &[session]),
            "release" => {
                let config = js.call(&configuration, "get", std::slice::from_ref(&session))?;
                if !js.is_undefined(&config) {
                    let result = js.record(&[
                        ("provider", js.get(&config, "provider")?),
                        ("model", js.get(&config, "model")?),
                    ])?;
                    optional(js, &result, js.get(&config, "memoryBindingId")?)?;
                    js.call(&configuration, "set", &[session, freeze(js, result)?])?;
                }
                Ok(js.undefined())
            }
            _ => {
                let state = js.call(&execution, "get", std::slice::from_ref(&session))?;
                let callback = callback(js, &state, &method)?;
                if method == "configure" {
                    let binding_id = js.opt_get(&js.get(&args, "memory")?, "bindingId")?;
                    let result = overlay(js, args)?;
                    optional(js, &result, binding_id)?;
                    js.call(&configuration, "set", &[session, freeze(js, result)?])?;
                    js.invoke(&callback, &js.undefined(), &[])
                } else {
                    js.invoke(&callback, &js.undefined(), &js.elements(&args)?)
                }
            }
        }
    })
}

fn callback<J: Js>(js: J, state: &J::Value, method: &str) -> JsResult<J> {
    let callback = match method {
        "stream" => js.opt_get(state, "0")?,
        "pending" => js.opt_get(state, "1")?,
        "compact" => js.opt_get(&js.opt_get(state, "2")?, "compact")?,
        _ => js.opt_get(&js.opt_get(state, "2")?, "onConfigure")?,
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
        js.set(result, "memoryBindingId", &value)?;
    }
    Ok(())
}
