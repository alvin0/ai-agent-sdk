use crate::js_glue::{Js, JsResult, Type, callback::callback_with};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let options = js.get_static(&args, "1")?;
    let first = js.get_static(&args, "0")?;
    if action == "copilotReadResponse" {
        return read(js, &hooks, [first, options, js.get_static(&args, "2")?]);
    }
    let fields = js.get_static(&args, "2")?;
    let callbacks = js.get_static(&args, "3")?;
    let capture = js.get_static(&args, "4")?;
    let fetch = js.get_static(&options, "fetch")?;
    let fetch = if js.is_undefined(&capture) && js.nullish(&fetch) {
        js.global_value("fetch")?
    } else {
        fetch
    };
    let init = js.get_static(&first, "init")?;
    let method = js.get_static(&init, "method")?;
    let method = if js.nullish(&method) { js.string("GET") } else { method };
    let request = js.record_static(&[
        ("method", method),
        ("url", js.global_call("String", &[js.get_static(&first, "url")?])?),
        ("headers", header_pairs(js, js.get_static(&init, "headers")?)?),
    ])?;
    let plan = js.object()?;
    js.spread(&plan, fields.clone())?;
    js.set_static(&plan, "operation", &js.get_static(&first, "operation")?)?;
    js.set_static(&plan, "request", &request)?;
    js.set_static(&plan, "body", &js.get_static(&init, "body")?)?;
    let host = js.object()?;
    if !js.is_undefined(&callbacks) {
        js.set_static(&host, "callbacks", &callbacks)?;
    }
    if js.equal(&js.get_static(&fields, "mode")?, &js.string("fetch")) {
        js.set_static(&host, "takeBody", &js.function(move |_| Ok(js.boolean(false)))?)?;
    }
    js.set_static(&host, "responseHeaders", &response_headers(js, capture)?)?;
    js.set_static(&host, "fetch", &fetch_effect(js, fetch, init)?)?;
    run(js, &hooks, [plan, host, options])
}

fn run<J: Js>(js: J, hooks: &J::Value, [plan, host, options]: [J::Value; 3]) -> JsResult<J> {
    for key in ["requestTimeoutMs", "maxResponseBytes", "maxResponseChunks"] {
        let value = js.get(&options, key)?;
        let value = if js.nullish(&value) { js.undefined() } else { value };
        js.set_static(&plan, key, &super::copilot_runtime::number(js, value)?)?;
    }
    super::copilot_runtime::task(
        js,
        (&js.get_static(hooks, "runtime")?, hooks),
        [plan, host, js.get_static(&options, "signal")?],
    )
}

pub(super) fn read<J: Js>(js: J, hooks: &J::Value, [response, options, mode]: [J::Value; 3]) -> JsResult<J> {
    let mode = if js.is_undefined(&mode) {
        js.string("read")
    } else {
        mode
    };
    let request = js.record_static(&[
        ("url", js.string("https://api.githubcopilot.com/")),
        ("method", js.string("GET")),
    ])?;
    let plan = js.record_static(&[("mode", mode), ("request", request)])?;
    let fetch = callback_with(js, &response, |js, response, _| {
        js.call(&js.global_value("Promise")?, "resolve", &[response])
    })?;
    let host = js.record_static(&[
        ("fetch", fetch),
        ("preserveResponse", js.boolean(true)),
        ("responseHeaders", response_headers(js, js.undefined())?),
    ])?;
    run(js, hooks, [plan, host, options])
}

fn fetch_effect<J: Js>(js: J, fetch: J::Value, init: J::Value) -> JsResult<J> {
    js.function(move |[url, fields, _]| {
        if js.type_of(&fetch) != Type::Function {
            return Err(js.error("TypeError", "Copilot HTTP requires fetch"));
        }
        let input = js.object()?;
        js.spread(&input, init.clone())?;
        for key in ["method", "redirect", "signal"] {
            let value = js.opt_get(&fields, key)?;
            if !js.is_undefined(&value) {
                js.set(&input, key, &value)?;
            }
        }
        let body = js.opt_get_static(&fields, "body")?;
        if js.is_instance(&body, &js.global_value("Uint8Array")?)? {
            let value = js.call(&js.new_instance("TextDecoder", &[])?, "decode", &[body])?;
            js.set_static(&input, "body", &value)?;
        }
        js.invoke(&fetch, &js.undefined(), &[url, input])
    })
}

fn response_headers<J: Js>(js: J, capture: J::Value) -> JsResult<J> {
    js.function(move |[response, _, _]| {
        if !js.is_undefined(&capture) {
            js.invoke(&capture, &js.undefined(), from_ref(&response))?;
        }
        let name = js.string("content-length");
        let value = js.call(&js.get_static(&response, "headers")?, "get", from_ref(&name))?;
        if js.type_of(&value) == Type::Null {
            js.array(&[])
        } else {
            js.array(&[js.array(&[name, value])?])
        }
    })
}

fn header_pairs<J: Js>(js: J, headers: J::Value) -> JsResult<J> {
    if js.is_array(&headers)? {
        return Ok(headers);
    }
    if js.type_of(&js.opt_get_static(&headers, "entries")?) == Type::Function {
        let iter = js.call_static(&headers, "entries", &[])?;
        return js.call(&js.global_value("Array")?, "from", &[iter]);
    }
    let headers = if js.nullish(&headers) { js.object()? } else { headers };
    let entries = js.call(&js.global_value("Object")?, "entries", &[headers])?;
    let mut present = Vec::new();
    for pair in js.elements(&entries)? {
        if !js.is_undefined(&js.get_static(&pair, "1")?) {
            present.push(pair);
        }
    }
    js.array(&present)
}
