use super::{Js, JsResult};
use crate::js_glue::callback::bind_callback;

pub(in crate::js_glue) fn bridge<J: Js>(js: J, api: J::Value) -> JsResult<J> {
    js.record(&[
        (
            "policy",
            bind_callback(js, &api, move |[api, name, input]| policy(js, &api, name, input))?,
        ),
        ("run", {
            let run = js.function5(move |[api, input, options, signal, _]| run(js, &api, [input, options, signal]))?;
            js.bind_private(&run, &[js.undefined(), api.clone()])?
        }),
        ("glue", js.get(&api, "sdkJsGlue")?),
    ])
}

fn policy<J: Js>(js: J, api: &J::Value, name: J::Value, input: J::Value) -> JsResult<J> {
    let replacer = js.function(move |[_, value, _]| {
        if js.numeric(&value).is_some_and(|num| !num.is_finite()) {
            js.object()
        } else {
            Ok(value)
        }
    })?;
    let input = js.call(&js.global_value("JSON")?, "stringify", &[input, replacer])?;
    let result = js.parse(js.call(api, "decisionPolicy", &[name, input])?)?;
    if js.has(&result, "Err")? {
        return Err(js.throw(rehydrate(js, api, js.get(&result, "Err")?, js.undefined())?));
    }
    js.get(&result, "Ok")
}

fn run<J: Js>(js: J, api: &J::Value, [input, options, signal]: [J::Value; 3]) -> JsResult<J> {
    let api = api.clone();
    super::promise(js, |_| async move {
        let host = js.call(&api, "createRustHost", &[options])?;
        let sleep =
            js.function(move |[ms, signal, _]| crate::js_glue::host_effects::timers::sleep_once(js, ms, signal))?;
        js.set(&host, "sleep", &sleep)?;
        let options = js.record(&[
            ("signal", signal),
            ("settleAfterAbort", js.boolean(true)),
            ("providerFailure", js.get(&api, "normalizeModelFailure")?),
            (
                "errorDetails",
                bind_callback(js, &api, move |[api, error, _]| {
                    match js.is_instance(&error, &js.get(&api, "ModelError")?) {
                        Ok(value) => js.record(&[("isModelError", js.boolean(value))]),
                        Err(error) => {
                            let _ = js.caught(error);
                            js.object()
                        }
                    }
                })?,
            ),
            (
                "rehydrateError",
                bind_callback(js, &api, move |[api, error, resolve]| {
                    rehydrate(js, &api, error, resolve)
                })?,
            ),
        ])?;
        if js.equal(&js.get(&input, "op")?, &js.string("batch")) {
            let decode = js.function(move |[items, resolve, _]| decode_batch(js, &items, resolve))?;
            js.define(&options, "decodeResult", &decode)?;
        }
        let task = js.call(&api, "decisionTask", &[js.stringify(input)?, js.get(&host, "sync")?])?;
        js.call(&api, "runRustTask", &[task, host, options])
    })
}

fn decode_batch<J: Js>(js: J, items: &J::Value, resolve: J::Value) -> JsResult<J> {
    let mut result = Vec::new();
    for item in js.elements(items)? {
        if js.equal(&js.get(&item, "status")?, &js.string("rejected")) {
            let entry = js.object()?;
            js.spread(&entry, item.clone())?;
            js.set(
                &entry,
                "reason",
                &js.invoke(&resolve, &js.undefined(), &[js.get(&item, "reason")?])?,
            )?;
            result.push(entry);
        } else {
            result.push(item);
        }
    }
    js.array(&result)
}

fn rehydrate<J: Js>(js: J, api: &J::Value, error: J::Value, resolve: J::Value) -> JsResult<J> {
    let message = js.get(&error, "message")?;
    if js.equal(&js.get(&error, "type")?, &js.string("Error")) {
        return js.new_instance("Error", &[message]);
    }
    let code = js.get(&error, "code")?;
    if !js.truthy(&code) {
        return Ok(error);
    }
    let details = js.object()?;
    js.spread(&details, js.get(&error, "failure")?)?;
    for key in ["status", "providerRetryAfterMs", "requestId"] {
        let value = js.get(&error, key)?;
        if !js.is_undefined(&value) {
            js.set(&details, key, &value)?;
        }
    }
    let cause = js.get(&details, "cause")?;
    if !js.is_undefined(&cause) && !js.is_undefined(&resolve) {
        js.set(&details, "cause", &js.invoke(&resolve, &js.undefined(), &[cause])?)?;
    }
    js.construct(&js.get(api, "ModelError")?, &[message, code, details])
}
