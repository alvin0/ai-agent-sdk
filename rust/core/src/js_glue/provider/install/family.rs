use super::{Js, JsResult, arguments, callback_with, evaluate, invoke, is_sdk_error, operate, restore};
use crate::js_glue::Type;
use std::slice::from_ref;

pub(super) fn create<J: Js>(js: J, data: &J::Value) -> JsResult<J> {
    let policy = callback_with(js, data, |js, data, args| {
        let [name, input, effects, custom] = arguments(js, args);
        if js.equal(&name, &js.string("jsonMedia")) {
            let value = js.get_static(&input, "0")?;
            if !js.nullish(&value) && js.type_of(&value) != Type::String {
                return Err(js.error("TypeError", "contentType?.split is not a function"));
            }
        }
        evaluate(js, &data, [name, input, effects, custom], false)
    })?;
    let configuration = callback_with(js, data, |js, data, args| {
        let [name, options, fallback] = arguments(js, args);
        configuration(js, &data, [name, options, fallback])
    })?;
    let run = callback_with(js, data, |js, data, args| {
        let [name, input, host, signal, stream, custom] = arguments(js, args);
        let options = js.record(&[("operation", name)])?;
        js.spread(&options, input)?;
        let hooks = js.get(&data, "hooks")?;
        let error_details = callback_with(js, &hooks, |js, hooks, args| {
            let [error] = arguments(js, args);
            is_sdk_error(js, &hooks, error)
        })?;
        let settings = js.record(&[
            ("rehydrateError", restore(js, &hooks, custom, false)?),
            ("errorDetails", error_details),
        ])?;
        if !js.is_undefined(&signal) {
            js.define(&settings, "signal", &signal)?;
        }
        operate(js, &data, [options, host, settings], (true, js.truthy(&stream)))
    })?;
    let callback = callback_with(js, data, |js, data, args| {
        let [name, callback] = arguments(js, args);
        let runtime = js.get(&data, "runtime")?;
        let hooks = js.get(&data, "hooks")?;
        let callbacks = js.new_instance("Map", &[])?;
        js.call(&callbacks, "set", &[name.clone(), callback])?;
        let host = invoke(js, &hooks, "createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
        let task = invoke(js, &runtime, "callHost", &[name, js.string("null")])?;
        invoke(js, &hooks, "runRustTask", &[task, host])
    })?;
    js.record(&[
        ("policy", policy),
        ("configuration", configuration),
        ("run", run),
        ("callback", callback),
    ])
}

fn configuration<J: Js>(js: J, data: &J::Value, [name, options, fallback]: [J::Value; 3]) -> JsResult<J> {
    let values = js.array(&[])?;
    let captured = js.new_instance("Map", &[])?;
    let state = js.record(&[("values", values.clone()), ("captured", captured), ("options", options)])?;
    let get = callback_with(js, &state, |js, state, args| {
        let [key] = arguments(js, args);
        let value = read(js, &state, &key)?;
        if js.is_undefined(&value)
            || (js.type_of(&value) == Type::Null
                && (js.equal(&key, &js.string("displayName")) || js.equal(&key, &js.string("baseUrl"))))
        {
            return Ok(js.null());
        }
        let values = js.get(&state, "values")?;
        let id = js.get(&values, "length")?;
        js.call(&values, "push", &[value])?;
        js.array(&[js.string("reference"), id])
    })?;
    let value = callback_with(js, &state, |js, state, args| {
        let [key] = arguments(js, args);
        let value = read(js, &state, &key)?;
        if js.equal(&key, &js.string("reasoningFormat")) && !js.is_undefined(&value) {
            js.record(&[("value", value)])
        } else {
            Ok(value)
        }
    })?;
    let effects = js.record(&[("get", get), ("value", value)])?;
    let fallback = if js.is_undefined(&fallback) {
        js.boolean(false)
    } else {
        fallback
    };
    let result = evaluate(js, data, [name, fallback, effects, js.undefined()], false)?;
    hydrate(js, result, &values)
}

fn read<J: Js>(js: J, state: &J::Value, key: &J::Value) -> JsResult<J> {
    let captured = js.get(state, "captured")?;
    if !js.truthy(&js.call(&captured, "has", from_ref(key))?) {
        let options = js.get(state, "options")?;
        let get = || js.call(&js.global_value("Reflect")?, "get", &[options.clone(), key.clone()]);
        let mut value = get()?;
        if js.equal(key, &js.string("models")) && !js.is_undefined(&value) {
            value = get()?;
        }
        js.call(&captured, "set", &[key.clone(), value])?;
    }
    js.call(&captured, "get", from_ref(key))
}

fn hydrate<J: Js>(js: J, value: J::Value, references: &J::Value) -> JsResult<J> {
    if js.is_array(&value)? {
        let tag = js.get(&value, "0")?;
        if js.equal(&tag, &js.string("reference")) {
            return js.call(
                &js.global_value("Reflect")?,
                "get",
                &[references.clone(), js.get(&value, "1")?],
            );
        }
        if js.equal(&tag, &js.string("literal")) {
            return js.get(&value, "1");
        }
    }
    if js.type_of(&value) != Type::Object {
        return Ok(value);
    }
    let object = js.global_value("Object")?;
    let mut entries = Vec::new();
    for entry in js.elements(&js.call(&object, "entries", &[value])?)? {
        entries.push(js.array(&[js.get(&entry, "0")?, hydrate(js, js.get(&entry, "1")?, references)?])?);
    }
    js.call(&object, "fromEntries", &[js.array(&entries)?])
}
