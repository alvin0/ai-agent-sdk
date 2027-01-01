//! Copilot flows that await the bridge: the token exchange, redirect rejection,
//! device-token polling and store-backed token acquisition.

use crate::js_glue::{
    Js, JsResult, Type,
    callback::bind_callback,
    promise::{Scope, promise},
};
use crate::provider_copilot::{
    acquisition::{Acquisition, acquire},
    device,
    http::REDIRECT_SUFFIX,
};

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = |index: &'static str| js.get_static(inputs, index);
    match action {
        "exchangeToken" => super::copilot_exchange::run(js, [input("0")?, input("1")?], hooks.clone()),
        "redirect" => redirect(js, inputs.clone(), hooks.clone()),
        "pollToken" => poll(js, [input("0")?, input("1")?, input("2")?], hooks.clone()),
        "getToken" => token(js, [input("0")?, input("1")?], hooks.clone()),
        _ => super::copilot_router::dispatch(js, action, inputs, hooks),
    }
}

fn redirect<J: Js>(js: J, inputs: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let response = js.get_static(&inputs, "0")?;
        let facts = js.record_static(&[
            ("status", js.get_static(&response, "status")?),
            ("type", js.get_static(&response, "type")?),
            ("redirected", js.get_static(&response, "redirected")?),
            ("url", js.get_static(&response, "url")?),
            ("requestedUrl", js.get_static(&inputs, "1")?),
        ])?;
        let rejected = js.call_static(&hooks, "copilotPolicy", &[js.string("redirect"), facts])?;
        if !js.truthy(&rejected) {
            return Ok(js.undefined());
        }
        let body = js.get_static(&response, "body")?;
        if js.type_of(&body) != Type::Null {
            let ignore = js.function(move |_| Ok(js.undefined()))?;
            let cancelled = js.call(&js.call_static(&body, "cancel", &[])?, "catch", &[ignore])?;
            let teardown = js.get_static(&inputs, "3")?;
            scope
                .wait_result(js.call_static(&hooks, "waitForSettlement", &[cancelled, teardown]))
                .await?;
        }
        let suffix = js.string(REDIRECT_SUFFIX);
        let message = js.call(
            &js.string("Copilot "),
            "concat",
            &[js.get_static(&inputs, "2")?, suffix],
        )?;
        let code = js.get(&js.get_static(&hooks, "COPILOT_ERROR_CODES")?, "REDIRECT_REJECTED")?;
        Err(js.throw(js.construct(&js.get_static(&hooks, "AgentSdkError")?, &[message, code])?))
    })
}

fn poll<J: Js>(js: J, [code, options, progress]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let issuer = js.get_static(&options, "oauthIssuer")?;
        let fallback = js.get_static(&hooks, "DEFAULT_COPILOT_OAUTH_ISSUER")?;
        let field = js.string("oauthIssuer");
        let pinned = js.call_static(&hooks, "issuerOf", &[field, issuer, fallback, options.clone()])?;
        let timer = js.call_static(&hooks, "timerOf", std::slice::from_ref(&options))?;
        let url = js.call_static(
            &hooks,
            "copilotUrl",
            &[pinned.clone(), js.get_static(&hooks, "DEVICE_TOKEN_PATH")?],
        )?;
        let json = || js.string(device::MEDIA);
        let headers = js.record_static(&[("accept", json()), ("content-type", json())])?;
        let init = js.record_static(&[("method", js.string(device::METHOD)), ("headers", headers)])?;
        let request = js.record_static(&[
            ("pinned", pinned),
            ("url", url),
            ("operation", js.string("device token")),
            ("init", init),
        ])?;
        let mut client = js.get_static(&options, "clientId")?;
        if js.nullish(&client) {
            client = js.get_static(&hooks, "COPILOT_OAUTH_CLIENT_ID")?;
        }
        let fields = js.record_static(&[("device", js.string("token")), ("code", code), ("clientId", client)])?;
        let callbacks = poll_callbacks(js, timer, progress, &hooks)?;
        let task = js.call_static(&hooks, "copilotHttpTask", &[request, options, fields, callbacks]);
        scope.wait_result(task).await
    })
}

fn poll_callbacks<J: Js>(js: J, timer: J::Value, progress: J::Value, hooks: &J::Value) -> JsResult<J> {
    let data = js.record_static(&[("timer", timer), ("progress", progress), ("hooks", hooks.clone())])?;
    let clock = bind_callback(js, &data, move |[data, _, _]| {
        js.call(&js.get_static(&data, "timer")?, "now", &[])
    })?;
    let report = bind_callback(js, &data, move |[data, raw, _]| {
        let notice = js.record_static(&[
            ("progress", js.get_static(&data, "progress")?),
            ("elapsed", js.get_static(&raw, "0")?),
            ("interval", js.get_static(&raw, "1")?),
        ])?;
        let deliver = bind_callback(js, &notice, move |[notice, _, _]| {
            let args = [js.get_static(&notice, "elapsed")?, js.get_static(&notice, "interval")?];
            js.opt_call(&js.get_static(&notice, "progress")?, "onPoll", &args)
        })?;
        js.call(&js.get_static(&data, "hooks")?, "notify", &[deliver])
    })?;
    let sleep = bind_callback(js, &data, move |[data, raw, signal]| {
        js.call(
            &js.get_static(&data, "hooks")?,
            "sleep",
            &[raw, signal, js.get_static(&data, "timer")?],
        )
    })?;
    let entry = |key: &str, value: J::Value| js.array(&[js.string(key), value]);
    let entries = js.array(&[entry("clock", clock)?, entry("poll", report)?, entry("sleep", sleep)?])?;
    js.new_instance("Map", &[entries])
}

fn token<J: Js>(js: J, [store, options]: [J::Value; 2], hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let mut signal = js.get_static(&options, "signal")?;
        if js.nullish(&signal) {
            signal = js.get(&js.new_instance("AbortController", &[])?, "signal")?;
        }
        let operation = js.record_static(&[
            ("signal", signal.clone()),
            ("logger", js.get_static(&hooks, "NULL_LOGGER")?),
        ])?;
        js.call_static(&signal, "throwIfAborted", &[])?;
        let captured = js.call_static(&hooks, "captureCopilotStore", &[store])?;
        acquire(Token {
            js,
            scope: &scope,
            hooks,
            captured,
            signal,
            operation,
            options,
        })
        .await
    })
}

struct Token<'a, J: Js> {
    js: J,
    scope: &'a Scope<J>,
    hooks: J::Value,
    captured: J::Value,
    signal: J::Value,
    operation: J::Value,
    options: J::Value,
}

impl<J: Js> Acquisition for Token<'_, J> {
    type Error = J::Error;
    type Record = (J::Value, J::Value);
    type Grant = [J::Value; 3];
    type Output = J::Value;
    type Cache = J::Value;

    async fn read(&mut self) -> JsResult<J, Self::Record> {
        read_source(self.js, self.scope, (&self.captured, &self.operation), &self.hooks).await
    }

    fn validate(&self, (file, record): Self::Record) -> JsResult<J, Self::Grant> {
        let js = self.js;
        js.call_static(&self.signal, "throwIfAborted", &[])?;
        let label = js.get_static(&self.captured, "label")?;
        js.call_static(&self.hooks, "requireGitHubToken", &[file.clone(), label.clone()])?;
        if js.is_undefined(&file) {
            return Err(js.error("TypeError", "Copilot credential is missing"));
        }
        Ok([file, record, label])
    }

    fn cache(&self) -> JsResult<J> {
        let js = self.js;
        let cache = js.get_static(&self.options, "tokenCache")?;
        if js.nullish(&cache) {
            return js.call_static(
                &self.hooks,
                "createCopilotTokenCache",
                std::slice::from_ref(&self.options),
            );
        }
        Ok(cache)
    }

    fn forced(&self) -> JsResult<J, bool> {
        let force = self.js.get_static(&self.options, "forceRefresh")?;
        Ok(self.js.type_of(&force) == Type::Boolean && self.js.truthy(&force))
    }

    fn invalidate(&self, cache: &Self::Cache) -> JsResult<J, ()> {
        self.js.call_static(cache, "invalidate", &[])?;
        Ok(())
    }

    async fn acquire(self, cache: Self::Cache, [file, record, label]: Self::Grant) -> JsResult<J> {
        let Self {
            js,
            operation,
            signal,
            scope,
            hooks,
            ..
        } = self;

        js.call_static(&signal, "throwIfAborted", &[])?;
        let mut revision = js.opt_get_static(&record, "revision")?;
        if js.nullish(&revision) {
            revision = js.null();
        }
        let source = js.record_static(&[("file", file), ("revision", revision), ("label", label)])?;
        let data = js.record_static(&[("cache", cache), ("source", source), ("operation", operation)])?;
        let acquire = bind_callback(js, &data, move |[data, _, _]| {
            let args = [js.get_static(&data, "source")?, js.get_static(&data, "operation")?];
            js.call(&js.get_static(&data, "cache")?, "acquire", &args)
        })?;
        scope
            .wait_result(js.call_static(&hooks, "copilotEffect", &[acquire, signal]))
            .await
    }
}

async fn read_source<J: Js>(
    js: J,
    scope: &Scope<J>,
    (captured, operation): (&J::Value, &J::Value),
    hooks: &J::Value,
) -> JsResult<J, (J::Value, J::Value)> {
    let kind = js.text(&js.get_static(captured, "kind")?).unwrap_or_default();
    let signal = js.get_static(operation, "signal")?;
    let store = js.get_static(captured, "store")?;
    let record = if kind == "versioned" {
        let data = js.record_static(&[("store", store.clone()), ("operation", operation.clone())])?;
        let read = bind_callback(js, &data, move |[data, _, _]| {
            js.call(
                &js.get_static(&data, "store")?,
                "read",
                &[js.get_static(&data, "operation")?],
            )
        })?;
        let effect = js.call_static(hooks, "copilotEffect", &[read, signal.clone()]);
        scope.wait_result(effect).await?
    } else {
        js.undefined()
    };
    let file = if kind == "legacy" {
        let read = bind_callback(js, &store, move |[store, _, _]| js.call_static(&store, "read", &[]))?;
        scope
            .wait_result(js.call_static(hooks, "copilotEffect", &[read, signal]))
            .await?
    } else {
        js.opt_get_static(&record, "value")?
    };
    Ok((file, record))
}
