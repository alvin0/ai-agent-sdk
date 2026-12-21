use super::{
    codex_adapter::versioned_marker,
    generation::{default, routes},
    values::freeze,
};
use crate::js_glue::{Js, JsResult, Type, callback::callback_with, promise::promise};

pub(super) fn adapter<J: Js>(js: J, options: J::Value, hooks: &J::Value) -> JsResult<J> {
    let store = js.opt_get_static(&options, "authStore")?;
    let captured = super::credential_store::capture(
        js,
        "copilotStore",
        store,
        &js.get_object_static(hooks, "copilotStoreHooks")?,
    )?;
    let build_hooks = js.get_object_static(hooks, "copilotBuildHooks")?;
    super::copilot_adapter::build(js, options, captured, build_hooks)
}

pub(super) fn plugin<J: Js>(js: J, options: J::Value, hooks: &J::Value) -> JsResult<J> {
    let store = js.opt_get_static(&options, "authStore")?;
    if js.type_of(&store) != Type::Object || !versioned_marker(js, &store)? {
        return Err(js.error(
            "TypeError",
            "copilotPlugin requires a Copilot credential store (the CAS variant)",
        ));
    }
    let id = default(js, js.get_static(&options, "id")?, || js.get_static(hooks, "route"))?;
    let routes = routes(js, &options, &id)?;
    let config = js.record_static(&[
        ("id", id),
        ("family", js.string("copilot")),
        ("displayName", js.get_static(hooks, "displayName")?),
        ("routes", routes.clone()),
    ])?;
    let mut target = js.get_static(&options, "defaultModel")?;
    if js.type_of(&target) == Type::String {
        let input = js.record_static(&[("id", target), ("routes", routes)])?;
        target = freeze(
            js,
            js.call_static(hooks, "copilotPolicy", &[js.string("defaultModel"), input])?,
        )?;
    }
    if !js.is_undefined(&target) {
        js.set_static(&config, "defaultModel", &target)?;
    }
    let setup = callback_with(js, &js.array(&[hooks.clone(), options])?, |js, data, args| {
        let registrar = args.first().cloned().unwrap_or_else(|| js.undefined());
        let adapter = adapter(js, js.get_static(&data, "1")?, &js.get_static(&data, "0")?)?;
        let remove = js.call_static(&registrar, "registerAdapter", &[adapter])?;
        callback_with(js, &remove, |js, remove, _| {
            js.invoke(&remove, &js.undefined(), &[])?;
            Ok(js.undefined())
        })
    })?;
    js.set_static(&config, "setup", &setup)?;
    js.call_static(hooks, "defineModelProviderPlugin", &[config])
}

pub(super) fn catalog<J: Js>(
    js: J,
    method: &str,
    [context, limits, fetch]: [J::Value; 3],
    hooks: J::Value,
) -> JsResult<J> {
    if method == "copilotPartitionCatalog" {
        let input = js.record_static(&[("body", context), ("maxModels", limits)])?;
        let snapshot = js.call_static(&hooks, "copilotPolicy", &[js.string("partition"), input])?;
        return super::copilot_support::freeze_snapshot(js, &snapshot, &hooks);
    }
    promise(js, |scope| async move {
        let base = js.get(&js.get_static(&context, "baseUrl")?, "href")?;
        let issuer = js.get_static(&hooks, "base")?;
        let allow = js.object()?;
        enable_http(js, &limits, &allow)?;
        let runtime = js.call_static(&hooks, "copilotContext", &[])?;
        let client = super::copilot_http::Http {
            js,
            hooks: runtime.clone(),
        };
        let pinned = client.issuer(
            js.string("baseUrl"),
            if js.nullish(&base) { issuer } else { base },
            &allow,
        )?;
        let url = client.path(pinned.clone(), js.get_static(&hooks, "path")?)?;
        let http = js.record_static(&[
            ("signal", js.get_static(&context, "signal")?),
            ("fetch", fetch),
            ("requestTimeoutMs", js.get_static(&limits, "timeoutMs")?),
            ("maxResponseBytes", js.get_static(&limits, "maxBytes")?),
            ("maxResponseChunks", js.get_static(&limits, "maxChunks")?),
        ])?;
        enable_http(js, &limits, &http)?;
        let init = js.record_static(&[
            ("method", js.string("GET")),
            ("headers", js.get_static(&context, "headers")?),
        ])?;
        let request = js.record_static(&[
            ("pinned", pinned),
            ("url", url),
            ("operation", js.string("model catalog")),
            ("init", init),
        ])?;
        let parameters = js.record_static(&[("maxModels", js.get_static(&limits, "maxModels")?)])?;
        let packet = js.array(&[request, http, parameters, js.undefined(), js.undefined()])?;
        let snapshot = scope
            .wait_result(super::copilot_bridge_http::dispatch(
                js,
                "copilotHttpRequest",
                packet,
                runtime,
            ))
            .await?;
        super::copilot_support::freeze_snapshot(js, &snapshot, &hooks)
    })
}

fn enable_http<J: Js>(js: J, limits: &J::Value, options: &J::Value) -> JsResult<J, ()> {
    if !js.is_undefined(&js.get_static(limits, "allowInsecureHttp")?) {
        js.set_static(
            options,
            "allowInsecureIssuer",
            &js.get_static(limits, "allowInsecureHttp")?,
        )?;
    }
    Ok(())
}
