//! Memory store and tool source definitions: methods captured once with their receivers, and
//! definition faults rebuilt as SDK errors.

use super::super::{
    Js, JsResult, Type,
    callback::{bind_callback, callback_with},
};
use super::{freeze, hook, policy};

/// Rethrows SDK errors and replaces every other failure with `AgentSdkError(message, code)`.
fn sdk_failure<J: Js>(
    js: J,
    hooks: &J::Value,
    error: J::Error,
    (message, codes, code): (&str, &str, &str),
) -> J::Error {
    let rebuilt = (|| {
        let error = js.caught(error)?;
        if js.is_instance(&error, &js.get(hooks, "AgentSdkError")?)? {
            return Ok(error);
        }
        let code = js.get(&js.get(hooks, codes)?, code)?;
        js.construct(&js.get(hooks, "AgentSdkError")?, &[js.string(message), code])
    })();
    match rebuilt {
        Ok(error) => js.throw(error),
        Err(error) => error,
    }
}

/// `fault.code === undefined ? new TypeError(message) : new AgentSdkError(message, code)`.
fn rebuild<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    bind_callback(js, hooks, move |[hooks, fault, _]| {
        let (code, message) = (js.get(&fault, "code")?, js.get(&fault, "message")?);
        if js.is_undefined(&code) {
            return js.new_instance("TypeError", &[message]);
        }
        js.construct(&js.get(&hooks, "AgentSdkError")?, &[message, code])
    })
}

/// `(...args) => Reflect.apply(method, receiver, args)` for a method read once from its receiver.
fn captured_method<J: Js>(js: J, receiver: J::Value, key: &str) -> JsResult<J> {
    let method = js.call(&js.global_value("Reflect")?, "get", &[receiver.clone(), js.string(key)]);
    let method = match method {
        Ok(method) => method,
        Err(error) => {
            js.caught(error)?;
            return Err(js.error("TypeError", "Method capture failed"));
        }
    };
    if js.type_of(&method) != Type::Function {
        return Err(js.error("TypeError", "Method is invalid"));
    }
    let state = js.record(&[("method", method), ("receiver", receiver)])?;
    callback_with(js, &state, move |js, state, args| {
        js.invoke(&js.get(&state, "method")?, &js.get(&state, "receiver")?, args)
    })
}

/// A memory store with captured `load` and `commit`; bindings require the definition marker.
pub(super) fn store<J: Js>(js: J, hooks: &J::Value, value: J::Value, marker: bool) -> JsResult<J> {
    let captured = (|| {
        let methods = js.object()?;
        for key in ["load", "commit"] {
            js.set(
                &methods,
                key,
                &js.function(move |[_, receiver, _]| captured_method(js, receiver, key))?,
            )?;
        }
        let args = [
            js.string("memoryStore"),
            value,
            methods,
            js.boolean(marker),
            rebuild(js, hooks)?,
        ];
        hook(js, hooks, "compositionOptions", &args)
    })();
    captured.map_err(|error| {
        sdk_failure(
            js,
            hooks,
            error,
            (
                "Memory store definition is invalid",
                "MEMORY_OPERATION_ERROR_CODES",
                "STORE_INVALID",
            ),
        )
    })
}

pub(super) fn binding<J: Js>(js: J, hooks: &J::Value, value: J::Value) -> JsResult<J> {
    let captured = (|| {
        let methods = js.object()?;
        let store = bind_callback(js, hooks, move |[hooks, value, _]| store(js, &hooks, value, true))?;
        js.set(&methods, "store", &store)?;
        let args = [
            js.string("memoryBinding"),
            value,
            methods,
            js.undefined(),
            rebuild(js, hooks)?,
        ];
        hook(js, hooks, "compositionOptions", &args)
    })();
    captured.map_err(|error| {
        sdk_failure(
            js,
            hooks,
            error,
            (
                "Memory binding is invalid",
                "MEMORY_OPERATION_ERROR_CODES",
                "BINDING_INVALID",
            ),
        )
    })
}

/// `toolSourceError` as a policy rehydrator.
fn source_fault<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    bind_callback(js, hooks, move |[hooks, fault, _]| {
        tool_source_error(js, &hooks, &fault)
    })
}

/// A tool source with its id read once and `snapshot` bound to the source.
pub(super) fn tool_source<J: Js>(js: J, hooks: &J::Value, value: J::Value, marker: bool) -> JsResult<J> {
    let captured = (|| {
        let source = hook(js, hooks, "objectValue", &[value])?;
        let state = js.record(&[("hooks", hooks.clone()), ("source", source)])?;
        let effect = bind_callback(js, &state, move |[state, kind, _]| {
            source_fact(js, &state, &js.text(&kind).unwrap_or_default())
        })?;
        let id = policy(
            js,
            hooks,
            ("toolSourceDefinition", js.boolean(marker)),
            (effect, Some(source_fault(js, hooks)?)),
        )?;
        let snapshot = bind_callback(js, &state, move |[state, options, _]| {
            js.invoke(&js.get(&state, "method")?, &js.get(&state, "source")?, &[options])
        })?;
        freeze(
            js,
            js.record(&[
                ("kind", js.string("tool-source")),
                ("apiVersion", js.get(hooks, "TOOL_SOURCE_API_VERSION")?),
                ("id", id),
                ("snapshot", snapshot),
            ])?,
        )
    })();
    captured.map_err(|error| {
        sdk_failure(
            js,
            hooks,
            error,
            (
                "Tool source definition is invalid",
                "TOOL_SOURCE_ERROR_CODES",
                "SNAPSHOT_INVALID",
            ),
        )
    })
}

fn source_fact<J: Js>(js: J, state: &J::Value, kind: &str) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let source = js.get(state, "source")?;
    if kind != "snapshot" {
        let value = hook(js, &hooks, "ownData", &[source, js.string(kind)])?;
        return hook(js, &hooks, "scalar", &[value]);
    }
    let method = match js.call(&js.global_value("Reflect")?, "get", &[source, js.string("snapshot")]) {
        Ok(method) => method,
        Err(error) => {
            js.caught(error)?;
            return Ok(js.string("unreadable"));
        }
    };
    let callable = js.type_of(&method) == Type::Function;
    js.set(state, "method", &method)?;
    Ok(js.string(if callable { "callable" } else { "invalid" }))
}

/// Every configured tool source, captured in order through `toolSources`.
pub(super) fn tool_sources<J: Js>(js: J, hooks: &J::Value, value: J::Value) -> JsResult<J> {
    let state = js.record(&[("hooks", hooks.clone()), ("value", value), ("captured", js.array(&[])?)])?;
    let effect = bind_callback(js, &state, move |[state, kind, payload]| {
        let hooks = js.get(&state, "hooks")?;
        if js.text(&kind).as_deref() == Some("sources") {
            let value = js.get(&state, "value")?;
            let entries = if js.is_undefined(&value) {
                js.array(&[])?
            } else {
                hook(js, &hooks, "arrayData", &[value, payload])?
            };
            js.set(&state, "entries", &entries)?;
            return js.get(&entries, "length");
        }
        let index = js.text(&js.global_call("String", &[payload])?).unwrap_or_default();
        let source = tool_source(js, &hooks, js.get(&js.get(&state, "entries")?, &index)?, true)?;
        js.call(&js.get(&state, "captured")?, "push", std::slice::from_ref(&source))?;
        js.get(&source, "id")
    })?;
    policy(
        js,
        hooks,
        ("toolSources", js.null()),
        (effect, Some(source_fault(js, hooks)?)),
    )?;
    freeze(js, js.get(&state, "captured")?)
}

/// An SDK error for a tool source fault, or an identity error naming the conflicting entries.
pub(super) fn tool_source_error<J: Js>(js: J, hooks: &J::Value, fault: &J::Value) -> JsResult<J> {
    let (code, message, conflict) = (
        js.get(fault, "code")?,
        js.get(fault, "message")?,
        js.get(fault, "conflict")?,
    );
    if js.is_undefined(&conflict) {
        return js.construct(&js.get(hooks, "AgentSdkError")?, &[message, code]);
    }
    let mut args = vec![code];
    for key in ["namespace", "firstIndex", "secondIndex"] {
        args.push(js.get(&conflict, key)?);
    }
    hook(js, hooks, "capabilityIdentityError", &args)
}
