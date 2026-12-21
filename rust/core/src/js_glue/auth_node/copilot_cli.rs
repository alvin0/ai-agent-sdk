//! The `copilot` auth command's effects: configure the file store, read the GitHub identity,
//! exchange for an API token, discover models through the learned endpoint router and log in
//! through device authorization.

use super::super::{
    Js, JsResult,
    callback::callback_with,
    promise::{Scope, promise},
};
use super::{arg, hook, optional_flag};

pub(super) const NAMES: [&str; 5] = ["configure", "read", "exchange", "models", "login"];

pub(super) fn effect<J: Js>(js: J, state: &J::Value, name: &str, _input: J::Value) -> JsResult<J> {
    let state = state.clone();
    match name {
        "configure" => {
            let path = js.get(&js.get(&state, "flags")?, "path")?;
            let location = hook(js, &state, "resolveCopilotAuthPath", &[path])?;
            js.set(&state, "location", &location)?;
            js.set(
                &state,
                "store",
                &hook(
                    js,
                    &state,
                    "fileCopilotCredentialStore",
                    std::slice::from_ref(&location),
                )?,
            )?;
            Ok(location)
        }
        "read" => promise(js, move |scope| async move { read(js, &scope, &state).await }),
        "exchange" => promise(js, move |scope| async move {
            match scope.wait_result(exchange(js, &state)).await {
                Ok(api) => js.record(&[
                    ("ok", js.boolean(true)),
                    ("expiresAtMs", js.get(&api, "expiresAtMs")?),
                    ("declaredApiEndpoint", js.get(&api, "declaredApiEndpoint")?),
                ]),
                Err(error) => {
                    let error = js.caught(error)?;
                    js.record(&[
                        ("ok", js.boolean(false)),
                        ("message", hook(js, &state, "message", &[error])?),
                    ])
                }
            }
        }),
        "models" => promise(js, move |scope| async move { models(js, &scope, &state).await }),
        _ => login(js, &state),
    }
}

async fn read<J: Js>(js: J, scope: &Scope<J>, state: &J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let options = js.record(&[
        ("signal", js.get(state, "signal")?),
        ("logger", js.get(&hooks, "logger")?),
    ])?;
    let read = scope
        .wait_result(js.call(&js.get(state, "store")?, "read", &[options]))
        .await?;
    let file = js.opt_get(&read, "value")?;
    js.set(state, "file", &file)?;
    let github = js.opt_get(&file, "github")?;
    let account = js.opt_get(&file, "account")?;
    let token = if js.nullish(&github) {
        js.undefined()
    } else {
        js.get(&js.get(&github, "token")?, "length")?
    };
    js.record(&[
        ("location", js.get(state, "location")?),
        ("signedIn", js.boolean(js.truthy(&token))),
        ("identity", js.opt_get(&account, "login")?),
        ("login", js.opt_get(&account, "login")?),
        ("accountId", js.opt_get(&account, "id")?),
        ("scope", js.opt_get(&github, "scope")?),
    ])
}

/// `exchangeCopilotToken(requireGitHubToken(file, location), { signal, githubApiBaseUrl? })`.
fn exchange<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let token = hook(
        js,
        state,
        "requireGitHubToken",
        &[js.get(state, "file")?, js.get(state, "location")?],
    )?;
    let options = js.record(&[("signal", js.get(state, "signal")?)])?;
    optional_flag(js, state, &options, ("githubApi", "githubApiBaseUrl"))?;
    hook(js, state, "exchangeCopilotToken", &[token, options])
}

async fn models<J: Js>(js: J, scope: &Scope<J>, state: &J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let api = scope.wait_result(exchange(js, state)).await?;
    let base = js.get(&hooks, "COPILOT_BASE_URL")?;
    let bearer = js.call(&js.string("Bearer "), "concat", &[js.get(&api, "token")?])?;
    let headers = js.record(&[
        ("authorization", bearer),
        ("editor-version", js.get(&hooks, "COPILOT_EDITOR_VERSION")?),
        (
            "editor-plugin-version",
            js.get(&hooks, "COPILOT_EDITOR_PLUGIN_VERSION")?,
        ),
    ])?;
    let request = js.record(&[
        ("provider", js.string("copilot")),
        ("baseUrl", js.new_instance("URL", std::slice::from_ref(&base))?),
        ("signal", js.get(state, "signal")?),
        ("headers", headers),
    ])?;
    let limits = hook(js, state, "resolveCopilotCatalogLimits", &[])?;
    let fetch = js.global_value("fetch")?;
    let snapshot = scope
        .wait_result(hook(js, state, "discoverCopilotModels", &[request, limits, fetch]))
        .await?;
    let router = hook(js, state, "createCopilotEndpointRouter", &[])?;
    let generation = js.get(&snapshot, "generation")?;
    js.call(&router, "learn", std::slice::from_ref(&generation))?;
    let empty = |list: &J::Value| -> JsResult<J, bool> { Ok(js.numeric(&js.get(list, "length")?) == Some(0.0)) };
    let none = empty(&generation)? && empty(&js.get(&snapshot, "embedding")?)?;
    let result = js.object()?;
    js.spread(&result, snapshot)?;
    js.set(&result, "generation", &js.call(&router, "snapshot", &[])?)?;
    js.set(&result, "base", &base)?;
    js.set(&result, "empty", &js.boolean(none))?;
    Ok(result)
}

/// `runCopilotDeviceLogin(store, { signal, oauthIssuer? }, progress)` with the device-login warning.
fn login<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let callbacks = hook(js, state, "progress", &[js.string("copilot")])?;
    let options = js.record(&[("signal", js.get(state, "signal")?)])?;
    optional_flag(js, state, &options, ("issuer", "oauthIssuer"))?;
    let bound = js.record(&[
        ("hooks", js.get(state, "hooks")?),
        ("prompt", js.get(&callbacks, "onPrompt")?),
    ])?;
    let on_prompt = callback_with(js, &bound, |js, bound, args| {
        let warning = js.get(&js.get(&bound, "hooks")?, "COPILOT_DEVICE_LOGIN_WARNING")?;
        js.invoke(
            &js.get(&bound, "prompt")?,
            &js.undefined(),
            &[arg(js, args, 0), warning],
        )
    })?;
    let progress = js.record(&[("onPrompt", on_prompt), ("onPoll", js.get(&callbacks, "onPoll")?)])?;
    hook(
        js,
        state,
        "runCopilotDeviceLogin",
        &[js.get(state, "store")?, options, progress],
    )
}
