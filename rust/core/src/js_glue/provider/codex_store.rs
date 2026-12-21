//! Codex credential-store effects, the catalog JSON read and the response-media fetch.

use crate::js_glue::{
    Js, JsResult, Type,
    callback::{bind_callback, callback_with},
    promise::promise,
};

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = |index: &'static str| js.get_static(inputs, index);
    match action {
        "credentialOperation" => {
            let mut signal = input("0")?;
            if js.nullish(&signal) {
                signal = js.get(hooks, "NEVER_ABORTED_SIGNAL")?;
            }
            js.record(&[("signal", signal), ("logger", js.get(hooks, "NULL_LOGGER")?)])
        }
        "readStore" => read_store(js, [input("0")?, input("1")?], hooks.clone()),
        "commitStore" => commit_store(js, inputs.clone(), hooks.clone()),
        "storeLabel" => js.get(&input("0")?, "label"),
        "readCatalogJson" => {
            let limits = input("1")?;
            let plan = js.object()?;
            js.spread(&plan, limits.clone())?;
            let mut what = js.get(&limits, "what")?;
            if js.nullish(&what) {
                what = js.string("model catalog");
            }
            js.set(&plan, "what", &what)?;
            js.set(&plan, "mode", &js.string("json"))?;
            js.call(hooks, "readResponse", &[input("0")?, plan, input("2")?])
        }
        "mediaFetch" => media_fetch(js, &input("0")?, hooks),
        _ => super::codex_browser::dispatch(js, action, inputs, hooks),
    }
}

fn versioned<J: Js>(js: J, captured: &J::Value) -> JsResult<J, bool> {
    Ok(js.text(&js.get(captured, "kind")?).as_deref() == Some("versioned"))
}

/// `effect(name, () => store[method](...args), signal)`.
fn store_effect<J: Js>(
    js: J,
    hooks: &J::Value,
    (name, method): (&str, &str),
    (store, args, signal): (J::Value, J::Value, J::Value),
) -> JsResult<J> {
    let data = js.record(&[("store", store), ("args", args), ("method", js.string(method))])?;
    let run = bind_callback(js, &data, move |[data, _, _]| {
        let method = js.text(&js.get(&data, "method")?).unwrap_or_default();
        js.call(
            &js.get(&data, "store")?,
            &method,
            &js.elements(&js.get(&data, "args")?)?,
        )
    })?;
    js.call(hooks, "effect", &[js.string(name), run, signal])
}

fn read_store<J: Js>(js: J, [captured, operation]: [J::Value; 2], hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let signal = js.get(&operation, "signal")?;
        let store = js.get(&captured, "store")?;
        let versioned = versioned(js, &captured)?;
        js.call(&signal, "throwIfAborted", &[])?;
        let args = if versioned {
            js.array(&[operation])?
        } else {
            js.array(&[])?
        };
        let read = store_effect(js, &hooks, ("storeRead", "read"), (store, args, signal));
        let value = scope.wait_result(read).await?;
        if !versioned {
            return js.record(&[("file", value), ("revision", js.null())]);
        }
        if js.is_undefined(&value) {
            return js.record(&[("file", js.undefined()), ("revision", js.null())]);
        }
        js.record(&[
            ("file", js.get(&value, "value")?),
            ("revision", js.get(&value, "revision")?),
        ])
    })
}

fn commit_store<J: Js>(js: J, inputs: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let captured = js.get_static(&inputs, "0")?;
        let file = js.get_static(&inputs, "1")?;
        let operation = js.get_static(&inputs, "3")?;
        let signal = js.get(&operation, "signal")?;
        let store = js.get(&captured, "store")?;
        let pending = if versioned(js, &captured)? {
            let change = js.record(&[("value", file), ("expectedRevision", js.get_static(&inputs, "2")?)])?;
            let args = js.array(&[change, operation])?;
            store_effect(js, &hooks, ("storeCommit", "commit"), (store, args, signal))
        } else {
            store_effect(js, &hooks, ("storeWrite", "write"), (store, js.array(&[file])?, signal))
        };
        scope.wait_result(pending).await?;
        Ok(js.undefined())
    })
}

/// The `/responses` endpoint under a base URL, or undefined when the base carries a query.
fn endpoint<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let url = match js.new_instance("URL", &[value]) {
        Ok(url) => url,
        Err(thrown) => {
            js.caught(thrown)?;
            return Ok(js.undefined());
        }
    };
    let present = |key: &str| -> JsResult<J, bool> {
        Ok(js.numeric(&js.get(&js.get(&url, key)?, "length")?).unwrap_or_default() > 0.0)
    };
    if present("search")? || present("hash")? {
        return Ok(js.undefined());
    }
    let href = js.text(&js.get(&url, "href")?).unwrap_or_default();
    Ok(js.string(&format!("{}/responses", href.trim_end_matches('/'))))
}

fn media_fetch<J: Js>(js: J, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let official = endpoint(js, js.get(options, "officialBaseUrl")?)?;
    let configured = endpoint(js, js.get(options, "baseUrl")?)?;
    let same = !js.is_undefined(&configured) && js.equal(&configured, &official);
    let state = js.record(&[
        ("options", options.clone()),
        ("official", js.boolean(same)),
        ("endpoint", configured),
        ("hooks", hooks.clone()),
    ])?;
    callback_with(js, &state, |js, state, args| {
        let input = args.first().cloned().unwrap_or_else(|| js.undefined());
        let init = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        promise(js, move |scope| async move {
            let mut fetch = js.get(&js.get(&state, "options")?, "fetch")?;
            if js.nullish(&fetch) {
                fetch = js.global_value("fetch")?;
            }
            let pending = js.invoke(&fetch, &js.undefined(), &[input.clone(), init]);
            let response = scope.wait_result(pending).await?;
            // HttpModelAdapter dispatches a URL string. Keeping the compatibility path
            // string-only avoids depending on optional Request/URL globals in minimal
            // standards runtimes and refuses to broaden the exception for other inputs.
            if js.type_of(&input) != Type::String || !missing_media(js, &state, &input, &response)? {
                return Ok(response);
            }
            let headers = js.new_instance("Headers", &[js.get(&response, "headers")?])?;
            js.call(
                &headers,
                "set",
                &[js.string("content-type"), js.string("text/event-stream")],
            )?;
            let init = js.record(&[
                ("status", js.get(&response, "status")?),
                ("statusText", js.get(&response, "statusText")?),
                ("headers", headers),
            ])?;
            js.new_instance("Response", &[js.get(&response, "body")?, init])
        })
    })
}

fn missing_media<J: Js>(js: J, state: &J::Value, url: &J::Value, response: &J::Value) -> JsResult<J, bool> {
    let headers = js.get(response, "headers")?;
    let facts = js.record(&[
        ("official", js.get(state, "official")?),
        ("url", url.clone()),
        ("endpoint", js.get(state, "endpoint")?),
        ("status", js.get(response, "status")?),
        ("body", js.boolean(js.type_of(&js.get(response, "body")?) != Type::Null)),
        ("media", js.call(&headers, "get", &[js.string("content-type")])?),
        ("redirected", js.get(response, "redirected")?),
        ("type", js.get(response, "type")?),
        ("responseUrl", js.get(response, "url")?),
    ])?;
    let hooks = js.get(state, "hooks")?;
    Ok(js.truthy(&js.call(&hooks, "policy", &[js.string("missingMedia"), facts])?))
}
