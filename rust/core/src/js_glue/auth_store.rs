use super::{Js, JsResult, Type, callback::callback_with, promise::promise};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let first = js.get(args, "0")?;
    match method {
        "authPath" => path(js, args, hooks),
        "authRevision" => validate(js, hooks, first, js.get(args, "1")?),
        "authEncode" => encode(js, first),
        _ => store(js, [first, js.get(args, "1")?], hooks, js.truthy(&js.get(args, "2")?)),
    }
}

fn path<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let provider = js.get(args, "0")?;
    let explicit = js.get(args, "1")?;
    let options = js.get(args, "2")?;
    let variable = js.get(args, "3")?;
    let default_path = js.get(args, "4")?;
    let input = js.record(&[
        ("provider", provider),
        ("explicit", explicit),
        ("defaultPath", default_path),
    ])?;
    let data = js.array(&[options, variable, hooks.clone()])?;
    let effect = callback_with(js, &data, |js, data, args| {
        let kind = args.first().cloned().unwrap_or_else(|| js.undefined());
        let value = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        let options = js.get(&data, "0")?;
        let hooks = js.get(&data, "2")?;
        if js.equal(&kind, &js.string("env")) {
            let env = js.get(&options, "env")?;
            let env = if js.nullish(&env) {
                js.call(&hooks, "environment", &[])?
            } else {
                env
            };
            return js.call(&js.global_value("Reflect")?, "get", &[env, js.get(&data, "1")?]);
        }
        let cwd = js.get(&options, "cwd")?;
        let cwd = if js.nullish(&cwd) {
            js.call(&hooks, "cwd", &[])?
        } else {
            cwd
        };
        let cwd = js.call(&hooks, "resolve", &[cwd])?;
        js.call(&hooks, "resolve", &[cwd, value])
    })?;
    js.call(hooks, "policy", &[js.string("path"), input, effect])
}

fn validate<J: Js>(js: J, hooks: &J::Value, provider: J::Value, expected: J::Value) -> JsResult<J> {
    let input = js.record(&[("provider", provider), ("expected", expected)])?;
    let fault = js.call(hooks, "policy", &[js.string("revisionInput"), input])?;
    if js.nullish(&fault) {
        return Ok(js.undefined());
    }
    let message = js.get(&fault, "message")?;
    let error = if js.equal(&js.get(&fault, "name")?, &js.string("TypeError")) {
        js.new_instance("TypeError", &[message])?
    } else {
        js.construct(&js.get(hooks, "AgentSdkError")?, &[message, js.get(&fault, "code")?])?
    };
    Err(js.throw(error))
}

fn encode<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let json = js.global_value("JSON")?;
    match js.call(&json, "stringify", &[value, js.null(), js.number(2.0)]) {
        Ok(encoded) => Ok(encoded),
        Err(error) => {
            js.caught(error)?;
            Ok(js.undefined())
        }
    }
}

fn store<J: Js>(js: J, [path, options]: [J::Value; 2], hooks: &J::Value, versioned: bool) -> JsResult<J> {
    let location = js.call(hooks, "resolveAuthPath", &[path, options])?;
    let state = js.record(&[("hooks", hooks.clone()), ("location", location.clone())])?;
    let read = callback_with(js, &state, move |js, state, args| {
        let operation = args.first().cloned().unwrap_or_else(|| js.undefined());
        promise(js, |scope| async move {
            let signal = if versioned {
                js.get(&operation, "signal")?
            } else {
                js.undefined()
            };
            let result = scope
                .wait_result(credential(js, &state, "read", [js.object()?, signal]))
                .await?;
            if !versioned {
                return js.opt_get(&result, "value");
            }
            if js.type_of(&result) == Type::Null {
                return Ok(js.undefined());
            }
            settle(js, &js.get(&state, "hooks")?, result)
        })
    })?;
    let write = write_callback(js, &state, versioned)?;
    if !versioned {
        return js.record(&[("location", location), ("read", read), ("write", write)]);
    }
    let label = js.get(hooks, "label")?;
    let label = if js.is_undefined(&label) { location } else { label };
    let definition = js.record(&[
        ("id", js.get(hooks, "id")?),
        ("label", label),
        ("read", read),
        ("commit", write),
    ])?;
    js.call(hooks, "defineCredentialStore", &[definition])
}

fn write_callback<J: Js>(js: J, state: &J::Value, versioned: bool) -> JsResult<J> {
    callback_with(js, state, move |js, state, args| {
        let input = args.first().cloned().unwrap_or_else(|| js.undefined());
        let operation = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        promise(js, |scope| async move {
            if !versioned {
                let payload = js.record(&[("encoded", encode(js, input)?)])?;
                scope
                    .wait_result(credential(js, &state, "write", [payload, js.undefined()]))
                    .await?;
                return Ok(js.undefined());
            }
            let signal = js.get(&operation, "signal")?;
            let hooks = js.get(&state, "hooks")?;
            let expected = js.get(&input, "expectedRevision")?;
            js.call(
                &hooks,
                "validateRevision",
                &[js.get(&hooks, "provider")?, expected.clone()],
            )?;
            let value = js.get(&input, "value")?;
            let value = if js.has(&hooks, "validate")? {
                js.call(&hooks, "validate", &[value])?
            } else {
                value
            };
            let payload = js.record(&[("expected", expected), ("encoded", encode(js, value)?)])?;
            let result = scope
                .wait_result(credential(js, &state, "commit", [payload, signal]))
                .await?;
            settle(js, &hooks, result)
        })
    })
}

fn credential<J: Js>(js: J, state: &J::Value, action: &str, [payload, signal]: [J::Value; 2]) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let provider = js.get(&hooks, "provider")?;
    let location = js.get(state, "location")?;
    js.call(
        &hooks,
        "credential",
        &[js.string(action), provider, location, payload, signal],
    )
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", from_ref(&value))
}

/// Stores that publish plain results (`hooks.plain`) skip the freeze.
fn settle<J: Js>(js: J, hooks: &J::Value, value: J::Value) -> JsResult<J> {
    if js.truthy(&js.get(hooks, "plain")?) {
        Ok(value)
    } else {
        freeze(js, value)
    }
}
