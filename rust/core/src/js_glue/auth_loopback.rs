use super::{
    Js, JsResult,
    callback::callback_with,
    promise::{Deferred, promise},
};
use std::slice::from_ref;

struct Browser<'a, J: Js> {
    js: J,
    options: &'a J::Value,
    hooks: &'a J::Value,
    controller: J::Value,
    signal: J::Value,
    completion: Deferred<J>,
    state: J::Value,
}

pub(super) fn open<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let signal = js.get(&options, "signal")?;
        let controller = js.new_instance("AbortController", &[])?;
        let own = js.get(&controller, "signal")?;
        let completion_signal = if js.is_undefined(&signal) {
            own
        } else {
            js.combine_abort_signals(&[signal.clone(), own])?
        };
        let completion = Deferred::new(js)?;
        let ignore = js.function(move |_| Ok(js.undefined()))?;
        js.call(&completion.promise, "catch", &[ignore])?;
        let state = js.record(&[
            ("options", options.clone()),
            ("hooks", hooks.clone()),
            ("completionSignal", completion_signal),
            ("resolve", completion.resolve.clone()),
            ("reject", completion.reject.clone()),
            ("completing", js.boolean(false)),
        ])?;
        let browser = Browser {
            js,
            options: &options,
            hooks: &hooks,
            controller,
            signal,
            completion,
            state,
        };
        let server = js.call(&hooks, "createServer", &[callback_with(js, &browser.state, serve)?])?;
        let port = scope.wait_result(browser.listen(&server)).await?;
        js.set(&browser.state, "port", &port)?;
        let result = browser.run(&scope, port).await;
        let closed = policy(js, (&hooks, &options), "closed", [js.undefined(), js.undefined()])?;
        js.call(
            &browser.controller,
            "abort",
            &[failure(js, &hooks, &closed, js.undefined())?],
        )?;
        js.call(&server, "close", &[])?;
        js.call(&server, "closeAllConnections", &[])?;
        result
    })
}

impl<J: Js> Browser<'_, J> {
    fn listen(&self, server: &J::Value) -> JsResult<J> {
        let js = self.js;
        let port = js.get(self.options, "port")?;
        let done = Deferred::new(js)?;
        let state = js.record(&[
            ("server", server.clone()),
            ("reject", done.reject),
            ("resolve", done.resolve),
            ("options", self.options.clone()),
            ("hooks", self.hooks.clone()),
            ("port", port.clone()),
        ])?;
        let on_error = callback_with(js, &state, |js, state, args| {
            let error = args.first().cloned().unwrap_or_else(|| js.undefined());
            let error = if js.equal(&js.get(&error, "code")?, &js.string("EADDRINUSE")) {
                let options = js.get(&state, "options")?;
                let hooks = js.get(&state, "hooks")?;
                let input = js.record(&[("port", js.get(&state, "port")?)])?;
                let fault = policy(js, (&hooks, &options), "unavailable", [input, js.undefined()])?;
                failure(js, &hooks, &fault, error)?
            } else {
                error
            };
            js.invoke(&js.get(&state, "reject")?, &js.undefined(), &[error])
        })?;
        js.call(server, "once", &[js.string("error"), on_error.clone()])?;
        js.set(&state, "onError", &on_error)?;
        let on_listen = callback_with(js, &state, |js, state, _| {
            let server = js.get(&state, "server")?;
            js.call(
                &server,
                "removeListener",
                &[js.string("error"), js.get(&state, "onError")?],
            )?;
            let port = js.get(&js.call(&server, "address", &[])?, "port")?;
            js.invoke(&js.get(&state, "resolve")?, &js.undefined(), &[port])
        })?;
        if let Err(error) = js.call(server, "listen", &[port, js.string("127.0.0.1"), on_listen]) {
            js.call(server, "removeListener", &[js.string("error"), on_error])?;
            return Err(error);
        }
        Ok(done.promise)
    }

    async fn run(&self, scope: &super::promise::Scope<J>, port: J::Value) -> JsResult<J> {
        let js = self.js;
        let path = js.get(self.options, "callbackPath")?;
        let uri = js.call(&js.string("http://localhost:"), "concat", &[port, path])?;
        let auth = scope.wait_result(js.call(self.options, "authorize", &[uri])).await?;
        js.set(&self.state, "authorization", &auth)?;
        let prompt = (|| {
            let callback = js.get(self.options, "prompt")?;
            if !js.nullish(&callback) {
                let input = js.record(&[("url", js.get(&auth, "url")?)])?;
                js.invoke(&callback, self.options, &[input])?;
            }
            Ok(())
        })();
        if let Err(error) = prompt {
            js.caught(error)?;
        }
        let input = js.record(&[
            ("provider", js.get(self.options, "provider")?),
            ("timeoutMs", js.call(self.options, "waitMs", &[])?),
        ])?;
        let callbacks = js.new_instance("Map", &[])?;
        let state = self.state.clone();
        let value = js.object()?;
        let result = value.clone();
        let completion = self.completion.promise.clone();
        let wait = js.function(move |_| {
            let result = result.clone();
            let completion = completion.clone();
            promise(js, move |scope| async move {
                let completed = scope.wait_result(Ok(completion)).await?;
                js.set(&result, "completed", &completed)?;
                Ok(js.undefined())
            })
        })?;
        let completing = js.function(move |_| js.get(&state, "completing"))?;
        for (name, callback) in [
            ("node.auth.loopback.wait", wait),
            ("node.auth.loopback.completing", completing),
        ] {
            js.call(&callbacks, "set", &[js.string(name), callback])?;
        }
        scope
            .wait_result(js.call(
                self.hooks,
                "task",
                &[js.string("browser.wait"), input, callbacks, self.signal.clone()],
            ))
            .await?;
        js.get(&value, "completed")
    }
}

fn serve<J: Js>(js: J, state: J::Value, args: &[J::Value]) -> JsResult<J> {
    let request = args.first().cloned().unwrap_or_else(|| js.undefined());
    let response = args.get(1).cloned().unwrap_or_else(|| js.undefined());
    let data = js.array(&[state.clone(), response.clone()])?;
    let on_error = callback_with(js, &data, |js, data, _| {
        let response = js.get(&data, "1")?;
        if js.truthy(&js.get(&response, "headersSent")?) {
            return js.call(&response, "destroy", &[]);
        }
        let state = js.get(&data, "0")?;
        let hooks = js.get(&state, "hooks")?;
        let options = js.get(&state, "options")?;
        respond(
            js,
            &response,
            policy(js, (&hooks, &options), "badRequest", [js.undefined(), js.undefined()])?,
        )
    })?;
    let pending = promise(js, move |scope| async move {
        handle(js, &scope, state, [request, response]).await
    })?;
    js.call(&pending, "catch", &[on_error])?;
    Ok(js.undefined())
}

async fn handle<J: Js>(
    js: J,
    scope: &super::promise::Scope<J>,
    state: J::Value,
    [request, response]: [J::Value; 2],
) -> JsResult<J> {
    let auth = js.get(&state, "authorization")?;
    let options = js.get(&state, "options")?;
    let hooks = js.get(&state, "hooks")?;
    let (disposition, capture) = request_policy(js, &state, (&hooks, &options), (request, &auth))?;
    if js.truthy(&disposition) {
        respond(js, &response, disposition.clone())?;
        let cancel = js.get(&disposition, "cancel")?;
        if js.truthy(&cancel) {
            js.invoke(
                &js.get(&state, "reject")?,
                &js.undefined(),
                &[failure(js, &hooks, &cancel, js.undefined())?],
            )?;
        }
        return Ok(js.undefined());
    }
    js.set(&state, "completing", &js.boolean(true))?;
    let result = scope
        .wait_result(js.call(
            &options,
            "complete",
            &[auth, js.get(&capture, "params")?, js.get(&state, "completionSignal")?],
        ))
        .await
        .and_then(|value| {
            respond(
                js,
                &response,
                policy(js, (&hooks, &options), "success", [js.undefined(), js.undefined()])?,
            )?;
            js.invoke(&js.get(&state, "resolve")?, &js.undefined(), &[value])
        });
    if let Err(error) = result {
        let reason = js.caught(error)?;
        respond(
            js,
            &response,
            policy(js, (&hooks, &options), "failed", [js.undefined(), js.undefined()])?,
        )?;
        js.invoke(&js.get(&state, "reject")?, &js.undefined(), &[reason])?;
    }
    Ok(js.undefined())
}

fn request_policy<J: Js>(
    js: J,
    state: &J::Value,
    (hooks, options): (&J::Value, &J::Value),
    (request, auth): (J::Value, &J::Value),
) -> JsResult<J, (J::Value, J::Value)> {
    let headers = js.get(&request, "headers")?;
    let host = js.get(&headers, "host")?;
    let method = js.get(&request, "method")?;
    let callback_path = js.get(options, "callbackPath")?;
    let auth_state = js.opt_get(auth, "state")?;
    let mut from_browser = false;
    for name in ["origin", "sec-fetch-site", "sec-fetch-dest", "referer"] {
        if !js.is_undefined(&js.get(&headers, name)?) {
            from_browser = true;
            break;
        }
    }
    let input = js.record(&[
        ("port", js.get(state, "port")?),
        ("host", host.clone()),
        ("method", method),
        ("callbackPath", callback_path),
        ("completing", js.get(state, "completing")?),
        ("state", auth_state),
        ("fromBrowser", js.boolean(from_browser)),
    ])?;
    let capture = js.object()?;
    let output = capture.clone();
    let parse = js.function(move |_| {
        let url = js.get(&request, "url")?;
        let url = if js.nullish(&url) { js.string("/") } else { url };
        let base = js.call(&js.string("http://"), "concat", from_ref(&host))?;
        let url = js.new_instance("URL", &[url, base])?;
        let params = js.get(&url, "searchParams")?;
        js.set(&output, "params", &params)?;
        js.record(&[
            ("pathname", js.get(&url, "pathname")?),
            ("states", js.call(&params, "getAll", &[js.string("state")])?),
        ])
    })?;
    Ok((policy(js, (hooks, options), "request", [input, parse])?, capture))
}

fn policy<J: Js>(
    js: J,
    (hooks, options): (&J::Value, &J::Value),
    method: &str,
    [input, effect]: [J::Value; 2],
) -> JsResult<J> {
    js.call(
        hooks,
        "browserPolicy",
        &[js.string(method), js.get(options, "provider")?, input, effect],
    )
}

fn failure<J: Js>(js: J, hooks: &J::Value, fault: &J::Value, cause: J::Value) -> JsResult<J> {
    let options = if js.is_undefined(&cause) {
        js.object()?
    } else {
        js.record(&[("cause", cause)])?
    };
    js.construct(
        &js.get(hooks, "AgentSdkError")?,
        &[js.get(fault, "message")?, js.get(fault, "code")?, options],
    )
}

fn respond<J: Js>(js: J, response: &J::Value, reply: J::Value) -> JsResult<J> {
    let headers = js.record(&[
        ("content-type", js.string("text/html; charset=utf-8")),
        ("cache-control", js.string("no-store")),
        ("content-security-policy", js.string("default-src 'none'")),
        ("connection", js.string("close")),
    ])?;
    js.call(response, "writeHead", &[js.get(&reply, "status")?, headers])?;
    js.call(response, "end", &[js.get(&reply, "page")?])
}
