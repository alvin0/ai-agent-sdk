//! The `codex` auth command's effects: configure the file store, read the signed-in identity,
//! report usage and log in through the browser or device authorization.

use super::super::{Js, JsResult, callback::callback_with, promise::promise};
use super::{arg, hook, optional_flag};

pub(super) const NAMES: [&str; 4] = ["configure", "read", "usage", "login"];

fn oauth<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let oauth = js.object()?;
    optional_flag(js, state, &oauth, ("issuer", "issuer"))?;
    Ok(oauth)
}

pub(super) fn effect<J: Js>(js: J, state: &J::Value, name: &str, input: J::Value) -> JsResult<J> {
    match name {
        "configure" => {
            let store = hook(
                js,
                state,
                "fileCodexAuthStore",
                &[js.get(&js.get(state, "flags")?, "path")?],
            )?;
            js.set(state, "store", &store)?;
            js.get(&store, "location")
        }
        "read" => {
            let state = state.clone();
            promise(js, move |scope| async move {
                let store = js.get(&state, "store")?;
                let file = scope.wait_result(js.call(&store, "read", &[])).await?;
                read_summary(js, &state, &store, file)
            })
        }
        "usage" => {
            let input = js.record(&[("authStore", js.get(state, "store")?), ("oauth", oauth(js, state)?)])?;
            hook(js, state, "getCodexNodeUsage", &[input])
        }
        _ => {
            let browser = js.truthy(&js.get(&input, "browser")?);
            let login = callback_with(js, state, move |js, state, args| {
                login(js, &state, browser, arg(js, args, 0))
            })?;
            hook(js, state, "withSignals", &[js.string("codex"), login])
        }
    }
}

fn read_summary<J: Js>(js: J, state: &J::Value, store: &J::Value, file: J::Value) -> JsResult<J> {
    let tokens = js.opt_get(&file, "tokens")?;
    let claims = if js.truthy(&tokens) {
        hook(js, state, "readJwtClaims", &[js.get(&tokens, "id_token")?])?
    } else {
        tokens.clone()
    };
    let stale = if js.truthy(&file) {
        hook(js, state, "shouldRefresh", &[file])?
    } else {
        file
    };
    let claim = |name: &str| js.opt_get(&claims, name);
    let first =
        |value: J::Value, fallback: &dyn Fn() -> JsResult<J>| if js.nullish(&value) { fallback() } else { Ok(value) };
    let account = first(claim("accountId")?, &|| js.opt_get(&tokens, "account_id"))?;
    let identity = first(claim("email")?, &|| claim("accountId"))?;
    js.record(&[
        ("location", js.get(store, "location")?),
        ("signedIn", js.boolean(!js.nullish(&tokens))),
        ("stale", stale),
        ("email", claim("email")?),
        ("planType", claim("planType")?),
        ("accountId", account),
        ("identity", identity),
    ])
}

fn login<J: Js>(js: J, state: &J::Value, browser: bool, signal: J::Value) -> JsResult<J> {
    let callbacks = hook(js, state, "progress", &[js.string("codex")])?;
    let options = js.object()?;
    js.spread(&options, oauth(js, state)?)?;
    js.set(&options, "signal", &signal)?;
    let store = js.get(state, "store")?;
    if !browser {
        return hook(js, state, "runDeviceCodeLogin", &[store, options, callbacks]);
    }
    optional_flag(js, state, &options, ("port", "port"))?;
    let progress = js.record(&[("onPrompt", js.get(&callbacks, "onBrowser")?)])?;
    hook(js, state, "runBrowserLogin", &[store, options, progress])
}
