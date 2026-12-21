//! Codex credential predicates, the model catalog exchange, bounded response reads,
//! credential-store effects and the response-media compatibility fetch.

use crate::js_glue::{
    Js, JsResult,
    callback::bind_callback,
    promise::{Scope, promise},
};

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = |index: &'static str| js.get_static(inputs, index);
    let policy = |name: &str, args: &[J::Value]| {
        let mut all = vec![js.string(name)];
        all.extend_from_slice(args);
        js.call(hooks, "policy", &all)
    };
    match action {
        "jwt" => super::codex_leaf::optional_policy(js, "jwt", input("0")?, hooks),
        "account" => {
            let field = field_reader(js, &input("0")?)?;
            let value = policy("account", &[js.null(), js.record(&[("field", field)])?])?;
            Ok(if js.nullish(&value) { js.undefined() } else { value })
        }
        "fedramp" => policy("fedramp", &[js.get(&input("0")?, "id_token")?]),
        "shouldRefresh" => should_refresh(js, input("0")?, input("1")?, hooks),
        "requireTokens" => {
            let tokens = js.opt_get(&input("0")?, "tokens")?;
            let access = bind_callback(js, &js.array(std::slice::from_ref(&tokens))?, move |[holder, _, _]| {
                js.opt_get(&js.get_static(&holder, "0")?, "access_token")
            })?;
            policy("requireTokens", &[input("1")?, js.record(&[("accessToken", access)])?])?;
            Ok(tokens)
        }
        "catalogModalities" => {
            let mut values = input("0")?;
            if js.nullish(&values) {
                values = js.null();
            }
            policy("catalogModalities", &[values])
        }
        "positiveInteger" => policy(
            "positiveInteger",
            &[js.array(&[input("0")?, input("1")?, js.string("Codex")])?],
        ),
        "discoverModels" => discover(js, inputs.clone(), hooks.clone()),
        "readResponse" => read_response(js, [input("0")?, input("1")?, input("2")?], hooks.clone()),
        _ => super::codex_store::dispatch(js, action, inputs, hooks),
    }
}

/// `field => record[field]`, the effect shape the policies read tokens through.
pub(super) fn field_reader<J: Js>(js: J, record: &J::Value) -> JsResult<J> {
    bind_callback(js, record, move |[record, name, _]| {
        js.get(&record, &js.text(&name).unwrap_or_default())
    })
}

fn should_refresh<J: Js>(js: J, file: J::Value, now: J::Value, hooks: &J::Value) -> JsResult<J> {
    let tokens = js.get(&file, "tokens")?;
    if js.nullish(&tokens) {
        return Ok(js.boolean(false));
    }
    let access = bind_callback(js, &tokens, move |[tokens, _, _]| js.get(&tokens, "access_token"))?;
    let last = bind_callback(js, &file, move |[file, _, _]| {
        let last = js.get(&file, "last_refresh")?;
        if js.nullish(&last) {
            return Ok(js.null());
        }
        js.call(&js.global_value("Date")?, "parse", &[last])
    })?;
    let effects = js.record(&[("accessToken", access), ("lastRefresh", last)])?;
    js.call(hooks, "policy", &[js.string("refreshDue"), now, effects])
}

fn discover<J: Js>(js: J, inputs: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let context = js.get_static(&inputs, "0")?;
        let facts = js.array(&[js.get(&context, "baseUrl")?, js.get_static(&inputs, "1")?])?;
        let url = js.call(&hooks, "policy", &[js.string("catalogUrl"), facts])?;
        let headers = js.get(&context, "headers")?;
        let input = js.record(&[
            ("url", url.clone()),
            (
                "headers",
                js.call(&js.global_value("Object")?, "entries", std::slice::from_ref(&headers))?,
            ),
            ("what", js.string("model catalog")),
            ("mode", js.string("catalog")),
        ])?;
        js.spread(&input, js.get_static(&inputs, "2")?)?;
        let state = js.record(&[
            ("url", url),
            ("headers", headers),
            ("fetch", js.get_static(&inputs, "3")?),
            ("hooks", hooks.clone()),
        ])?;
        let fetch = bind_callback(js, &state, move |[state, _, init]| catalog_fetch(js, state, init))?;
        let host = js.record(&[("preserveResponse", js.boolean(true)), ("fetch", fetch)])?;
        let args = [js.string("codexExchange"), input, host, js.get(&context, "signal")?];
        scope.wait_result(js.call(&hooks, "task", &args)).await
    })
}

fn catalog_fetch<J: Js>(js: J, state: J::Value, init: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let mut signal = js.opt_get(&init, "signal")?;
        if js.nullish(&signal) {
            signal = js.null();
        }
        let url = js.get(&state, "url")?;
        let request = js.record(&[
            ("headers", js.get(&state, "headers")?),
            ("signal", signal),
            ("redirect", js.string("manual")),
        ])?;
        let fetch = js.get(&state, "fetch")?;
        let response = scope
            .wait_result(js.invoke(&fetch, &js.undefined(), &[url.clone(), request]))
            .await?;
        let guard = [response.clone(), url, js.string("model catalog"), js.number(30_000.0)];
        let hooks = js.get(&state, "hooks")?;
        scope
            .wait_result(js.call(&hooks, "rejectCodexRedirect", &guard))
            .await?;
        Ok(response)
    })
}

fn read_response<J: Js>(js: J, [response, plan, signal]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let state = js.record(&[("response", response)])?;
        let input = js.record(&[("url", js.string("https://response.invalid/"))])?;
        js.spread(&input, plan)?;
        let fetch = bind_callback(js, &state, move |[state, _, _]| {
            js.call(&js.global_value("Promise")?, "resolve", &[js.get(&state, "response")?])
        })?;
        let on_cancel = bind_callback(js, &state, move |[state, value, _]| {
            js.set(&state, "cancelled", &value)?;
            Ok(js.undefined())
        })?;
        let host = js.record(&[
            ("preserveResponse", js.boolean(true)),
            ("fetch", fetch),
            ("onCancelBody", on_cancel),
        ])?;
        let args = [js.string("codexExchange"), input, host, signal.clone()];
        let error = match scope.wait_result(js.call(&hooks, "task", &args)).await {
            Ok(value) => return Ok(value),
            Err(error) => js.caught(error)?,
        };
        cancel_after_overflow(js, &scope, (&state, &error), (&hooks, signal)).await?;
        Err(js.throw(error))
    })
}

/// A body abandoned for exceeding its bound still holds a socket until cancelled.
async fn cancel_after_overflow<J: Js>(
    js: J,
    scope: &Scope<J>,
    (state, error): (&J::Value, &J::Value),
    (hooks, signal): (&J::Value, J::Value),
) -> JsResult<J, ()> {
    let cancelled = js.get(state, "cancelled")?;
    if js.is_undefined(&cancelled) || !js.is_instance(error, &js.global_value("RangeError")?)? {
        return Ok(());
    }
    let cancel = bind_callback(js, state, move |[state, _, _]| js.get(&state, "cancelled"))?;
    let entries = js.array(&[js.array(&[js.string("cancel"), cancel])?])?;
    let host = js.record(&[("callbacks", js.new_instance("Map", &[entries])?)])?;
    let input = js.record(&[("timeout", js.number(30_000.0))])?;
    let pending = js.call(hooks, "task", &[js.string("cancelSse"), input, host, signal]);
    if let Err(thrown) = scope.wait_result(pending).await {
        js.caught(thrown)?;
    }
    Ok(())
}
