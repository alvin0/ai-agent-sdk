use super::{Js, JsResult, callback_with, checked_limit, failed, invoke, promise, start_operation, succeeded};
use crate::js_glue::promise::Scope;

pub(super) fn create<J: Js>(js: J, hooks: J::Value, options: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let operation = start_operation(js, &hooks, js.get(&options, "logger")?, "agent-card-resolve")?;
        let result = resolve(&scope, js, &hooks, options).await;
        finish(js, &hooks, &operation, result)
    })
}

async fn resolve<J: Js>(scope: &Scope<J>, js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let options = invoke(js, hooks, "snapshotLinkOptions", &[options])?;
    validate_source(js, &options)?;
    let client = js.get(&options, "client")?;
    if !js.is_undefined(&client) {
        return make_link(js, hooks, [js.get(&options, "client")?, options, js.undefined()]);
    }
    let card = js.get(&options, "agentCard")?;
    let snapshot = js.object()?;
    if !js.is_undefined(&card) {
        js.spread(&snapshot, options.clone())?;
        invoke(
            js,
            hooks,
            "validateAgentCard",
            &[js.get(&options, "agentCard")?, snapshot.clone()],
        )?;
        let fetch = guarded_fetch(js, hooks, &options, &snapshot)?;
        let factory = factory(js, hooks, [&options, &snapshot], fetch)?;
        let deadline = deadline(js, hooks, &options)?;
        let client = create_card_link(scope, js, hooks, [options, snapshot, factory, deadline.clone()]).await;
        js.call(&deadline, "dispose", &[])?;
        return client;
    }
    let base = invoke(
        js,
        hooks,
        "validateEndpoint",
        &[js.get(&options, "baseUrl")?, options.clone()],
    )?;
    js.spread(&snapshot, options.clone())?;
    let fetch = guarded_fetch(js, hooks, &options, &snapshot)?;
    let legacy = js.get(&options, "legacyCompat")?;
    let legacy = if js.nullish(&legacy) { js.boolean(false) } else { legacy };
    let configuration = js.record(&[
        ("fetchImpl", fetch.clone()),
        ("legacyCompat", js.record(&[("enabled", legacy)])?),
    ])?;
    let resolver = js.construct(&js.get(hooks, "DefaultAgentCardResolver")?, &[configuration])?;
    let deadline = deadline(js, hooks, &options)?;
    let data = js.record(&[
        ("options", options),
        ("snapshot", snapshot),
        ("resolver", resolver),
        ("base", base),
        ("fetch", fetch),
        ("deadline", deadline.clone()),
    ])?;
    let result = discover(scope, js, hooks, &data).await;
    js.call(&deadline, "dispose", &[])?;
    result
}

fn validate_source<J: Js>(js: J, options: &J::Value) -> JsResult<J, ()> {
    let mut sources = 0;
    for key in ["client", "agentCard", "baseUrl"] {
        sources += u8::from(!js.is_undefined(&js.get(options, key)?));
    }
    crate::a2a::links::source(sources).map_err(|error| js.error("TypeError", &error.0))
}

async fn create_card_link<J: Js>(
    scope: &Scope<J>,
    js: J,
    hooks: &J::Value,
    [options, snapshot, factory, deadline]: [J::Value; 4],
) -> JsResult<J> {
    let data = js.record(&[("factory", factory), ("options", options.clone())])?;
    let callback = callback_with(js, &data, |js, data, _| {
        let factory = js.get(&data, "factory")?;
        js.call(
            &factory,
            "createFromAgentCard",
            &[js.get(&js.get(&data, "options")?, "agentCard")?],
        )
    })?;
    let signal = js.get(&deadline, "signal")?;
    let pending = invoke(
        js,
        hooks,
        "runA2AEffect",
        &[js.string("createClient"), callback, signal],
    );
    let client = scope.wait_result(pending).await?;
    make_link(js, hooks, [client, snapshot, js.get(&options, "agentCard")?])
}

async fn discover<J: Js>(scope: &Scope<J>, js: J, hooks: &J::Value, data: &J::Value) -> JsResult<J> {
    let options = js.get(data, "options")?;
    let snapshot = js.get(data, "snapshot")?;
    let signal = js.get(&js.get(data, "deadline")?, "signal")?;
    let callback = callback_with(js, data, |js, data, _| {
        let href = js.get(&js.get(&data, "base")?, "href")?;
        let path = js.get(&js.get(&data, "options")?, "cardPath")?;
        js.call(&js.get(&data, "resolver")?, "resolve", &[href, path])
    })?;
    let pending = invoke(
        js,
        hooks,
        "runA2AEffect",
        &[js.string("resolveAgentCard"), callback, signal.clone()],
    );
    let card = scope.wait_result(pending).await?;
    js.call(&signal, "throwIfAborted", &[])?;
    invoke(js, hooks, "validateAgentCard", &[card.clone(), snapshot.clone()])?;
    let factory = factory(js, hooks, [&options, &snapshot], js.get(data, "fetch")?)?;
    let work = js.record(&[("factory", factory), ("card", card.clone())])?;
    let callback = callback_with(js, &work, |js, work, _| {
        js.call(
            &js.get(&work, "factory")?,
            "createFromAgentCard",
            &[js.get(&work, "card")?],
        )
    })?;
    let pending = invoke(
        js,
        hooks,
        "runA2AEffect",
        &[js.string("createClient"), callback, signal],
    );
    let client = scope.wait_result(pending).await?;
    make_link(js, hooks, [client, snapshot, card])
}

fn deadline<J: Js>(js: J, hooks: &J::Value, options: &J::Value) -> JsResult<J> {
    let timeout = checked_limit(js, hooks, options, ("timeoutMs", 2_147_483_647.0))?;
    invoke(js, hooks, "createA2AScope", &[timeout])
}

fn guarded_fetch<J: Js>(js: J, hooks: &J::Value, options: &J::Value, snapshot: &J::Value) -> JsResult<J> {
    let mut fetch = js.get(options, "fetch")?;
    if js.nullish(&fetch) {
        fetch = js.global_value("fetch")?;
    }
    invoke(js, hooks, "endpointFetch", &[fetch, snapshot.clone()])
}

fn factory<J: Js>(js: J, hooks: &J::Value, [options, snapshot]: [&J::Value; 2], fetch: J::Value) -> JsResult<J> {
    let factory = js.get(options, "clientFactory")?;
    if !js.nullish(&factory) {
        return Ok(factory);
    }
    let factory_options = js.object()?;
    js.spread(&factory_options, snapshot.clone())?;
    js.set(&factory_options, "fetch", &fetch)?;
    invoke(js, hooks, "defaultFactory", &[factory_options])
}

fn make_link<J: Js>(js: J, hooks: &J::Value, args: [J::Value; 3]) -> JsResult<J> {
    js.construct(&js.get(hooks, "A2AAgentLink")?, &args)
}

pub(super) fn link<J: Js>(js: J, hooks: J::Value, team: J::Value, options: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let operation = start_operation(js, &hooks, js.get(&options, "logger")?, "link")?;
        let pending = create(js, hooks.clone(), options.clone());
        let linked = scope.wait_result(pending).await.and_then(|transport| {
            let registration = js.record(&[("name", js.get(&options, "name")?), ("transport", transport.clone())])?;
            if !js.is_undefined(&js.get(&options, "description")?) {
                js.set(&registration, "description", &js.get(&options, "description")?)?;
            }
            let removal = js.call(&team, "linkAgent", &[registration])?;
            Ok((transport, removal))
        });
        let (transport, removal) = finish(js, &hooks, &operation, linked)?;
        let data = js.record(&[("hooks", hooks), ("options", options), ("remove", removal)])?;
        let unlink = callback_with(js, &data, |js, data, _| remove(js, &data, false))?;
        let report = callback_with(js, &data, |js, data, _| remove(js, &data, true))?;
        let result = js.record(&[("link", transport), ("unlink", unlink), ("unlinkWithReport", report)])?;
        js.call(&js.global_value("Object")?, "freeze", &[result])
    })
}

fn remove<J: Js>(js: J, data: &J::Value, reporting: bool) -> JsResult<J> {
    let hooks = js.get(data, "hooks")?;
    let prior = js.get(data, "report")?;
    if !js.is_undefined(&prior) {
        if !reporting {
            return Ok(js.undefined());
        }
        return invoke(
            js,
            &hooks,
            "unlinkReport",
            &[js.get(&prior, "status")?, js.boolean(true), js.get(&prior, "error")?],
        );
    }
    let logger = js.get(&js.get(data, "options")?, "logger")?;
    let operation = start_operation(js, &hooks, logger, "unlink")?;
    let result = (|| {
        js.invoke(&js.get(data, "remove")?, &js.undefined(), &[])?;
        save_report(js, &hooks, data, crate::a2a::links::UnlinkStatus::Unlinked)?;
        succeeded(js, &operation, "success")?;
        Ok(js.undefined())
    })();
    if let Err(error) = result {
        let report = save_report(js, &hooks, data, crate::a2a::links::UnlinkStatus::Failed)?;
        let reason = js.caught(error)?;
        failed(js, &hooks, &operation, &reason)?;
        return if reporting { Ok(report) } else { Err(js.throw(reason)) };
    }
    if reporting {
        js.get(data, "report")
    } else {
        Ok(js.undefined())
    }
}

fn save_report<J: Js>(
    js: J,
    hooks: &J::Value,
    data: &J::Value,
    status: crate::a2a::links::UnlinkStatus,
) -> JsResult<J> {
    let report = invoke(
        js,
        hooks,
        "unlinkReport",
        &[js.string(status.name()), js.boolean(false)],
    )?;
    js.set(data, "report", &report)?;
    Ok(report)
}

fn finish<J: Js, T>(
    js: J,
    hooks: &J::Value,
    operation: &Option<[J::Value; 2]>,
    result: JsResult<J, T>,
) -> JsResult<J, T> {
    let result = result.and_then(|value| {
        succeeded(js, operation, "success")?;
        Ok(value)
    });
    match result {
        Ok(value) => Ok(value),
        Err(error) => {
            let reason = js.caught(error)?;
            failed(js, hooks, operation, &reason)?;
            Err(js.throw(reason))
        }
    }
}
