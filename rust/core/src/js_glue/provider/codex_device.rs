use super::{
    codex_http::{cancel, required},
    codex_refresh::policy,
};
use crate::js_glue::{
    Js, JsResult,
    callback::callback_with,
    promise::{Scope, promise},
};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    let [first, second, third] = args;
    match action {
        "codexDeviceCode" => promise(js, |scope| async move { request(js, &scope, &hooks, first).await }),
        "codexDevicePoll" => promise(js, |scope| async move {
            poll(js, &hooks, [first, second, third], &scope).await
        }),
        "codexExchangeCode" => promise(js, |scope| async move {
            exchange(js, &scope, &hooks, [first, second, third]).await
        }),
        _ => auth_file(js, &hooks, first),
    }
}

async fn request<J: Js>(js: J, scope: &Scope<J>, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let issuer = js.call(hooks, "issuerOf", from_ref(&options))?;
    let url = js.call(&issuer, "concat", &[js.string("/api/accounts/deviceauth/usercode")])?;
    let fields = js.record(&[("client_id", js.call(hooks, "clientIdOf", from_ref(&options))?)])?;
    let init = post(js, "application/json", js.stringify(fields)?)?;
    let response = scope
        .wait_result(js.call(hooks, "oauthFetch", &[options.clone(), url, init]))
        .await?;
    cancel_failed(js, &response)?;
    let status = js.get(&response, "status")?;
    policy((js, hooks), "deviceStatus", js.array(&[status, issuer.clone()])?, None)?;
    let body = scope
        .wait_result(js.call(
            hooks,
            "readJson",
            &[response, js.string("the device-code endpoint"), options],
        ))
        .await?;
    policy((js, hooks), "deviceCode", js.array(&[issuer, body])?, None)
}

async fn poll<J: Js>(
    js: J,
    hooks: &J::Value,
    [code, options, progress]: [J::Value; 3],
    scope: &Scope<J>,
) -> JsResult<J> {
    let issuer = js.call(hooks, "issuerOf", from_ref(&options))?;
    let url = js.call(&issuer, "concat", &[js.string("/api/accounts/deviceauth/token")])?;
    let plan = js.record(&[("interval", js.get(&code, "intervalSeconds")?)])?;
    let data = js.record(&[
        ("hooks", hooks.clone()),
        ("code", code),
        ("options", options.clone()),
        ("progress", progress),
        ("url", url),
    ])?;
    let callback = callback_with(js, &data, |js, data, args| {
        let elapsed = args.first().cloned().unwrap_or_else(|| js.undefined());
        let signal = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        promise(js, |scope| async move {
            poll_effect(js, &scope, data, [elapsed, signal]).await
        })
    })?;
    let callbacks = js.new_instance("Map", &[js.array(&[js.array(&[js.string("poll"), callback])?])?])?;
    let host = js.record(&[("callbacks", callbacks)])?;
    scope
        .wait_result(js.call(
            hooks,
            "task",
            &[js.string("codexPoll"), plan, host, js.get(&options, "signal")?],
        ))
        .await
}

async fn poll_effect<J: Js>(js: J, scope: &Scope<J>, data: J::Value, [elapsed, signal]: [J::Value; 2]) -> JsResult<J> {
    if let Err(error) = js.opt_call(&js.get(&data, "progress")?, "onPoll", &[elapsed]) {
        js.caught(error)?;
    }
    let hooks = js.get(&data, "hooks")?;
    let options = with_signal(js, &data, &signal)?;
    let url = js.get(&data, "url")?;
    let code = js.get(&data, "code")?;
    let fields = js.record(&[
        ("device_auth_id", js.get(&code, "deviceAuthId")?),
        ("user_code", js.get(&code, "userCode")?),
    ])?;
    let init = post(js, "application/json", js.stringify(fields)?)?;
    let response = scope
        .wait_result(js.call(&hooks, "oauthFetch", &[options, url, init]))
        .await?;
    if cancel_failed(js, &response)? {
        return js.record(&[("status", js.get(&response, "status")?)]);
    }
    let endpoint = js.string("the device-token endpoint");
    let body = scope
        .wait_result(js.call(
            &hooks,
            "readJson",
            &[response.clone(), endpoint.clone(), with_signal(js, &data, &signal)?],
        ))
        .await?;
    let status = js.get(&response, "status")?;
    let grant = js.record(&[
        (
            "authorizationCode",
            required((js, &hooks), &body, "authorization_code", &endpoint)?,
        ),
        (
            "codeVerifier",
            required((js, &hooks), &body, "code_verifier", &endpoint)?,
        ),
    ])?;
    js.record(&[("status", status), ("grant", grant)])
}

async fn exchange<J: Js>(
    js: J,
    scope: &Scope<J>,
    hooks: &J::Value,
    [grant, options, redirect]: [J::Value; 3],
) -> JsResult<J> {
    let issuer = js.call(hooks, "issuerOf", from_ref(&options))?;
    let facts = js.array(&[
        issuer.clone(),
        js.get(&grant, "authorizationCode")?,
        js.get(&grant, "codeVerifier")?,
        redirect,
        js.call(hooks, "clientIdOf", from_ref(&options))?,
    ])?;
    let form = js.new_instance("URLSearchParams", &[policy((js, hooks), "exchangeForm", facts, None)?])?;
    let url = js.call(&issuer, "concat", &[js.string("/oauth/token")])?;
    let init = post(
        js,
        "application/x-www-form-urlencoded",
        js.call(&form, "toString", &[])?,
    )?;
    let response = scope
        .wait_result(js.call(hooks, "oauthFetch", &[options.clone(), url, init]))
        .await?;
    cancel_failed(js, &response)?;
    policy(
        (js, hooks),
        "exchangeStatus",
        js.array(&[js.get(&response, "status")?])?,
        None,
    )?;
    let endpoint = js.string("the token endpoint");
    let body = scope
        .wait_result(js.call(hooks, "readJson", &[response, endpoint.clone(), options]))
        .await?;
    js.record(&[
        ("id_token", required((js, hooks), &body, "id_token", &endpoint)?),
        ("access_token", required((js, hooks), &body, "access_token", &endpoint)?),
        (
            "refresh_token",
            required((js, hooks), &body, "refresh_token", &endpoint)?,
        ),
    ])
}

fn auth_file<J: Js>(js: J, hooks: &J::Value, tokens: J::Value) -> JsResult<J> {
    let now = js.call(&js.new_instance("Date", &[])?, "toISOString", &[])?;
    let tokens = callback_with(js, &tokens, |_, tokens, _| Ok(tokens))?;
    let random = js.function(move |_| js.call(&js.global_value("crypto")?, "randomUUID", &[]))?;
    let effects = js.record(&[("tokens", tokens), ("randomId", random)])?;
    policy((js, hooks), "authFile", now, Some(effects))
}

fn cancel_failed<J: Js>(js: J, response: &J::Value) -> JsResult<J, bool> {
    let failed = !js.truthy(&js.get(response, "ok")?);
    if failed {
        cancel(js, response)?;
    }
    Ok(failed)
}

fn with_signal<J: Js>(js: J, data: &J::Value, signal: &J::Value) -> JsResult<J> {
    let options = js.object()?;
    js.spread(&options, js.get(data, "options")?)?;
    js.set(&options, "signal", signal)?;
    Ok(options)
}

fn post<J: Js>(js: J, content_type: &str, body: J::Value) -> JsResult<J> {
    let headers = js.record(&[("content-type", js.string(content_type))])?;
    js.record(&[("method", js.string("POST")), ("headers", headers), ("body", body)])
}
