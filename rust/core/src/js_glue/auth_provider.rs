use super::{Js, JsResult, callback::callback_with, iterable};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let original = js.get(args, "0")?;
    let kind = js.text(&js.get(args, "1")?).unwrap_or_default();
    if method == "authCodexLegacyPlugin" {
        return legacy_plugin(js, hooks, original);
    }
    let config = options(js, hooks, &original, &kind)?;
    if method == "authCodexImage" {
        js.set(&config, "prompt", &js.get(&original, "prompt")?)?;
        if !js.is_undefined(&js.get(&original, "signal")?) {
            js.set(&config, "signal", &js.get(&original, "signal")?)?;
        }
        return js.call(hooks, "create", &[config]);
    }
    if method == "authProviderCreate" {
        let name = js.text(&js.get(args, "2")?).unwrap_or_default();
        return js.invoke(&js.get(hooks, &name)?, &js.undefined(), &[config]);
    }
    Ok(config)
}

fn options<J: Js>(js: J, hooks: &J::Value, original: &J::Value, kind: &str) -> JsResult<J> {
    let config = js.object()?;
    let (account, store) = if kind == "standalone" {
        let account = js.get(original, "account")?;
        let store = js.get(original, "authStore")?;
        let rest = js.object()?;
        js.copy_except(&rest, original, &["account", "authStore"])?;
        js.spread(&config, js.call(hooks, "withDefaultNodeFetch", &[rest])?)?;
        (account, store)
    } else {
        let input = if kind == "antigravity" {
            js.call(hooks, "withAntigravityOAuthEnvironment", from_ref(original))?
        } else {
            original.clone()
        };
        js.spread(&config, js.call(hooks, "withDefaultNodeFetch", &[input])?)?;
        let store = js.get(original, "authStore")?;
        let account = if js.nullish(&store) && kind != "legacy" {
            js.get(original, "account")?
        } else {
            js.undefined()
        };
        (account, store)
    };
    let store = if !js.nullish(&store) {
        store
    } else if kind == "legacy" {
        js.call(hooks, "store", &[])?
    } else {
        let path = if js.is_undefined(&account) {
            js.undefined()
        } else {
            let account = if kind == "standalone" {
                account
            } else {
                js.get(original, "account")?
            };
            js.call(hooks, "accountPath", &[account])?
        };
        js.call(hooks, "store", &[path])?
    };
    js.set(&config, "authStore", &store)?;
    Ok(config)
}

fn legacy_plugin<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let object = js.global_value("Object")?;
    let configured = js.get(&options, "routes")?;
    let routes = if js.nullish(&configured) {
        js.array(&[js.string("codex")])?
    } else {
        iterable::collect(js, &configured)?
    };
    let routes = js.call(&object, "freeze", &[routes])?;
    let adapter = js.call(hooks, "adapter", &[options])?;
    let setup = callback_with(js, &js.array(&[routes, adapter])?, |js, state, args| {
        let registrar = args.first().cloned().unwrap_or_else(|| js.undefined());
        js.call(
            &registrar,
            "registerAdapter",
            &[js.get(&state, "0")?, js.get(&state, "1")?],
        )?;
        Ok(js.undefined())
    })?;
    let result = js.record(&[
        ("id", js.string("codex")),
        ("displayName", js.string("Codex")),
        ("setup", setup),
    ])?;
    js.call(&object, "freeze", &[result])
}
