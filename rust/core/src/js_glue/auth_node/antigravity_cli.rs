//! The `antigravity` auth command's effects: configure the (optionally named) file store, read
//! the signed-in account, list models, read the credential revision and log in through the browser.

use super::super::{Js, JsResult, promise::promise};
use super::{hook, optional_flag};

pub(super) const NAMES: [&str; 5] = ["configure", "read", "models", "revision", "login"];

pub(super) fn effect<J: Js>(js: J, state: &J::Value, name: &str, input: J::Value) -> JsResult<J> {
    let signal = js.get(state, "signal")?;
    match name {
        "configure" => configure(js, state),
        "read" => read(js, state, signal),
        "models" => {
            let options = js.record(&[("authStore", js.get(state, "store")?)])?;
            let adapter = hook(js, state, "antigravityNodeAdapter", &[options])?;
            js.call(&adapter, "listModels", &[js.string("antigravity"), signal])
        }
        "revision" => {
            let location = js.get(state, "location")?;
            hook(js, state, "antigravityFileRevision", &[location, signal])
        }
        _ => login(js, state, &input, signal),
    }
}

fn configure<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let flags = js.get(state, "flags")?;
    let account = js.get(&flags, "account")?;
    let named = if js.is_undefined(&account) {
        account
    } else {
        hook(js, state, "antigravityAccountAuthPath", &[account])?
    };
    let path = js.get(&flags, "path")?;
    let path = if js.nullish(&path) { named } else { path };
    let location = hook(js, state, "resolveAntigravityAuthPath", &[path])?;
    js.set(state, "location", &location)?;
    let store = hook(
        js,
        state,
        "fileAntigravityCredentialStore",
        std::slice::from_ref(&location),
    )?;
    js.set(state, "store", &store)?;
    Ok(location)
}

fn read<J: Js>(js: J, state: &J::Value, signal: J::Value) -> JsResult<J> {
    let state = state.clone();
    promise(js, move |scope| async move {
        let hooks = js.get(&state, "hooks")?;
        let options = js.record(&[("signal", signal), ("logger", js.get(&hooks, "logger")?)])?;
        let reading = js.call(&js.get(&state, "store")?, "read", &[options]);
        let file = js.opt_get(&scope.wait_result(reading).await?, "value")?;
        let account = js.opt_get(&file, "account")?;
        let expires = if js.nullish(&file) {
            js.undefined()
        } else {
            js.get(&js.get(&file, "tokens")?, "expires_at")?
        };
        js.record(&[
            ("location", js.get(&state, "location")?),
            ("signedIn", js.boolean(!js.is_undefined(&file))),
            ("projectId", js.opt_get(&file, "projectId")?),
            ("email", js.opt_get(&account, "email")?),
            ("expires", expires),
        ])
    })
}

fn login<J: Js>(js: J, state: &J::Value, input: &J::Value, signal: J::Value) -> JsResult<J> {
    let options = js.record(&[("expectedRevision", js.get(input, "revision")?), ("signal", signal)])?;
    optional_flag(js, state, &options, ("projectId", "projectId"))?;
    let no_open = js.get(&js.get(state, "flags")?, "noOpen")?;
    let callbacks = hook(js, state, "progress", &[js.string("antigravity"), no_open])?;
    let progress = js.record(&[("onPrompt", js.get(&callbacks, "onBrowser")?)])?;
    hook(
        js,
        state,
        "runAntigravityBrowserLogin",
        &[js.get(state, "store")?, options, progress],
    )
}
