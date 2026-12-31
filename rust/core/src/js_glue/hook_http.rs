//! HTTP hook handlers. The request policy, transport task and response
//! limits are Rust-owned; Node supplies fetch, process facts and errors.
use super::{
    Js, JsResult, Type,
    callback::bind_callback,
    promise::{Scope, promise},
};

pub(super) fn create<J: Js>(js: J, options: J::Value, expand: J::Value, hooks: J::Value) -> JsResult<J> {
    let timeout = js.call(&hooks, "timeoutMs", &[js.get(&options, "timeoutMs")?])?;
    let limit = js.call(&hooks, "maxOutputBytes", &[js.get(&options, "maxOutputBytes")?])?;
    let allowed = js.get(&options, "allowedEnvVars")?;
    let allowed = if js.is_undefined(&allowed) {
        allowed
    } else {
        js.call(&js.global_value("Array")?, "from", &[allowed])?
    };
    let data = js.record(&[
        ("options", options),
        ("hooks", hooks),
        ("timeout", timeout),
        ("limit", limit),
        ("allowed", allowed),
        ("expand", js.boolean(js.truthy(&expand))),
    ])?;
    bind_callback(js, &data, move |[data, input, _]| {
        promise(js, |scope| async move {
            let result = run(js, &scope, &data, input).await;
            result.or_else(|error| failure(js, &data, error))
        })
    })
}

/// Keep a handler's own error; wrap anything else as the HTTP hook's failure.
fn failure<J: Js>(js: J, data: &J::Value, error: J::Error) -> JsResult<J> {
    let error = js.caught(error)?;
    let class = js.get(&js.get(data, "hooks")?, "HookHandlerError")?;
    let Some(message) = crate::node::hooks::http_failure(js.is_instance(&error, &class)?) else {
        return Err(js.throw(error));
    };
    let cause = js.record(&[("cause", error)])?;
    Err(js.throw(js.construct(&class, &[js.string(message), cause])?))
}

async fn run<J: Js>(js: J, scope: &Scope<J>, data: &J::Value, input: J::Value) -> JsResult<J> {
    let hooks = js.get(data, "hooks")?;
    let options = js.get(data, "options")?;
    let process = js.get(&hooks, "process")?;
    let project = js.get(&options, "projectDir")?;
    let base = if js.nullish(&project) {
        js.call(&process, "cwd", &[])?
    } else {
        project
    };
    let cwd = js.call(&hooks, "resolve", &[base])?;
    let environment = js.get(&process, "env")?;
    let lookup = bind_callback(js, &environment, move |[environment, _, name]| {
        js.get(&environment, &js.text(&name).unwrap_or_default())
    })?;
    let request = js.record(&[
        ("headers", js.get(&options, "headers")?),
        ("cwd", cwd.clone()),
        ("allowed", js.get(data, "allowed")?),
        ("expand", js.get(data, "expand")?),
    ])?;
    let expanded = js.call(&hooks, "policy", &[js.string("headers"), request, lookup])?;
    let headers = js.new_instance("Headers", &[])?;
    for pair in js.elements(&expanded)? {
        js.call(&headers, "set", &[js.get(&pair, "0")?, js.get(&pair, "1")?])?;
    }
    let (key, value) = crate::node::hooks::HTTP_MEDIA_TYPE;
    js.call(&headers, "set", &[js.string(key), js.string(value)])?;
    let url = js.get(&options, "url")?;
    let payload = js.record(&[
        ("timeout", js.get(data, "timeout")?),
        ("limit", js.get(data, "limit")?),
        ("url", js.global_call("String", std::slice::from_ref(&url))?),
        ("headers", js.call(&js.global_value("Array")?, "from", &[headers])?),
        ("wire", js.call(&hooks, "wireJson", &[input.clone(), cwd])?),
    ])?;
    let host = transport(js, data)?;
    let bridge = js.call(&hooks, "bridge", &[])?;
    let running = js.call(
        &bridge,
        "run",
        &[js.string("hooks.http"), payload, host, js.get(&input, "signal")?],
    );
    let output = scope.wait_result(running).await?;
    if js.type_of(&output) == Type::Null {
        return Ok(js.undefined());
    }
    js.call(
        &hooks,
        "mapOutput",
        &[
            js.get(&input, "hookEventName")?,
            output,
            js.get(&options, "onDiagnostic")?,
        ],
    )
}

fn transport<J: Js>(js: J, data: &J::Value) -> JsResult<J> {
    js.record(&[
        ("preserveResponse", js.boolean(true)),
        ("fetch", fetch(js, data)?),
        ("takeBody", take_body(js, data)?),
        ("rehydrateError", rehydrate(js, data)?),
    ])
}

/// Fetch with redirects refused and the request body decoded once.
fn fetch<J: Js>(js: J, data: &J::Value) -> JsResult<J> {
    bind_callback(js, data, move |[data, _, init]| {
        let options = js.get(&data, "options")?;
        let supplied = js.get(&options, "fetch")?;
        let fetch = if js.nullish(&supplied) {
            js.global_value("fetch")?
        } else {
            supplied
        };
        let present = !js.nullish(&init);
        let field = |key| {
            if present {
                js.get(&init, key)
            } else {
                Ok(js.undefined())
            }
        };
        let request = js.object()?;
        js.spread(&request, init.clone())?;
        js.set(&request, "headers", &js.new_instance("Headers", &[field("headers")?])?)?;
        js.set(&request, "redirect", &js.string("error"))?;
        let decoder = js.new_instance("TextDecoder", &[])?;
        js.set(&request, "body", &js.call(&decoder, "decode", &[field("body")?])?)?;
        js.invoke(&fetch, &js.undefined(), &[js.get(&options, "url")?, request])
    })
}

/// Take the body only when the policy admits it; otherwise release it.
fn take_body<J: Js>(js: J, data: &J::Value) -> JsResult<J> {
    bind_callback(js, data, move |[data, response, _]| {
        let hooks = js.get(&data, "hooks")?;
        let length = js.call(&js.get(&response, "headers")?, "get", &[js.string("content-length")])?;
        let facts = js.record(&[
            ("status", js.get(&response, "status")?),
            ("length", length),
            ("limit", js.get(&data, "limit")?),
        ])?;
        let take = js.call(&hooks, "policy", &[js.string("takeBody"), facts])?;
        if !js.truthy(&take) {
            let body = js.get(&response, "body")?;
            if !js.nullish(&body) {
                let cancelled = js.call(&body, "cancel", &[])?;
                js.call(&cancelled, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
            }
        }
        Ok(take)
    })
}

/// Restore a handler error carried as the cause of a transport failure.
fn rehydrate<J: Js>(js: J, data: &J::Value) -> JsResult<J> {
    let hooks = js.get(data, "hooks")?;
    bind_callback(js, &hooks, move |[hooks, error, cause]| {
        let original = js.get(&error, "cause")?;
        let original = if js.nullish(&original) {
            js.undefined()
        } else {
            js.invoke(&cause, &js.undefined(), &[original])?
        };
        let class = js.get(&hooks, "HookHandlerError")?;
        if crate::node::hooks::http_failure(js.is_instance(&original, &class)?).is_none() {
            return Ok(original);
        }
        let detail = js.record(&[("cause", original)])?;
        js.construct(&class, &[js.get(&error, "message")?, detail])
    })
}
