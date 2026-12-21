use super::{Js, JsResult, cancel_response, endpoint_policy, facts, invoke, nonempty, suppress};
use crate::js_glue::{
    Type,
    callback::{CallbackScope, bind_callback},
    promise::{Scope, promise, race_abort, race_abort_discard},
};

pub(super) fn start<J: Js>(js: J, state: J::Value, [input, init]: [J::Value; 2]) -> JsResult<J> {
    let options = js.get(&state, "options")?;
    let hooks = js.get(&state, "hooks")?;
    let timeout = js.get(&options, "timeoutMs")?;
    let message = js.call(
        &js.string("MCP HTTP operation exceeded its "),
        "concat",
        &[js.get(&options, "timeoutMs")?, js.string("ms deadline")],
    )?;
    let lifetime = invoke(
        js,
        &hooks,
        "createAbortTimeoutScope",
        &[timeout, message, {
            let signal = js.opt_get(&init, "signal")?;
            if js.nullish(&signal) { js.undefined() } else { signal }
        }],
    )?;
    let signal = js.get(&lifetime, "signal")?;
    let job = Fetch {
        js,
        hooks,
        options,
        signal: signal.clone(),
        lifetime: lifetime.clone(),
        state: js.record(&[("fetch", js.get(&state, "fetch")?)])?,
    };
    let pending = promise(js, |scope| job.run(scope, input, init))?;
    let raced = match race_abort(js, &pending, signal, "MCP operation aborted") {
        Ok(raced) => raced,
        Err(error) => {
            suppress(js, &pending)?;
            js.call(&js.global_value("Promise")?, "reject", &[js.caught(error)?])?
        }
    };
    let cleanup = bind_callback(js, &lifetime, move |[lifetime, failure, _]| {
        js.call(&lifetime, "dispose", &[])?;
        Err(js.throw(failure))
    })?;
    js.call(&raced, "catch", &[cleanup])
}

#[derive(Clone)]
struct Fetch<J: Js> {
    js: J,
    hooks: J::Value,
    options: J::Value,
    signal: J::Value,
    lifetime: J::Value,
    state: J::Value,
}

impl<J: Js> Fetch<J> {
    async fn run(self, scope: Scope<J>, input: J::Value, init: J::Value) -> JsResult<J> {
        let js = self.js;
        let initial = js.object()?;
        js.spread(&initial, init)?;
        js.set(&initial, "signal", &self.signal)?;
        js.set(&initial, "redirect", &js.string("manual"))?;
        js.set(&self.state, "init", &initial)?;
        let mut callbacks = CallbackScope::new(js);
        let map = js.new_instance("Map", &[])?;
        for name in ["resolve", "validate", "fetch", "cancel"] {
            let job = self.clone();
            let callback = callbacks.function(move |[payload, _, _]| job.effect(name, payload))?;
            js.call(&map, "set", &[js.string(name), callback])?;
        }
        let url = js.global_call("String", &[input])?;
        let policy = endpoint_policy(js, &self.options)?;
        js.set(
            &policy,
            "validate",
            &js.boolean(!js.is_undefined(&js.get(&self.options, "validateEndpoint")?)),
        )?;
        for key in ["allowRedirects", "maxTransportBytes"] {
            js.set(&policy, key, &js.get(&self.options, key)?)?;
        }
        let facts = js.record(&[
            ("url", url),
            ("options", policy),
            ("maxHops", js.get(&js.get(&self.hooks, "defaults")?, "maxRedirectHops")?),
        ])?;
        scope
            .wait_result(invoke(
                js,
                &self.hooks,
                "runMcpTask",
                &[js.string("guardedFetch"), facts, map, self.signal.clone()],
            ))
            .await?;
        self.response()
    }

    fn effect(&self, name: &str, payload: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "resolve" => {
                let url = js.new_instance("URL", &[js.get(&payload, "url")?, js.get(&payload, "base")?])?;
                let facts = facts(js, &url)?;
                js.set(&facts, "href", &js.get(&url, "href")?)?;
                Ok(facts)
            }
            "validate" => {
                let signal = self.signal.clone();
                let options = self.options.clone();
                promise(js, |scope| validate(js, scope, [options, signal, payload]))
            }
            "fetch" => self.fetch(payload),
            _ => {
                let response = js.get(&self.state, "response")?;
                if js.is_undefined(&response) {
                    return Ok(js.undefined());
                }
                let timeout = self.timeout()?;
                let state = self.state.clone();
                let hooks = self.hooks.clone();
                promise(js, |scope| async move {
                    scope
                        .wait_result(cancel_response(js, &response, &hooks, timeout))
                        .await?;
                    js.set(&state, "response", &js.undefined())?;
                    Ok(js.undefined())
                })
            }
        }
    }

    fn timeout(&self) -> JsResult<J> {
        self.js.get(&self.options, "teardownTimeoutMs")
    }

    fn fetch(&self, payload: J::Value) -> JsResult<J> {
        let js = self.js;
        let update = js.get(&payload, "update")?;
        let mut init = js.get(&self.state, "init")?;
        if !js.equal(&update, &js.null()) {
            init = redirect_init(js, init, &update)?;
            js.set(&self.state, "init", &init)?;
        }
        let job = self.clone();
        let timeout = self.timeout()?;
        promise(js, |scope| async move {
            let url = js.new_instance("URL", &[js.get(&payload, "url")?])?;
            let received = scope
                .wait_result(job.fetch_pending(&[url, init.clone()], timeout.clone()))
                .await?;
            js.set(&job.state, "response", &received)?;
            match head(js, &received, &init) {
                Ok(facts) => Ok(facts),
                Err(error) => {
                    scope
                        .wait_result(cancel_response(js, &received, &job.hooks, timeout))
                        .await?;
                    Err(error)
                }
            }
        })
    }

    fn fetch_pending(&self, args: &[J::Value], timeout: J::Value) -> JsResult<J> {
        let js = self.js;
        let result = js.invoke(&js.get(&self.state, "fetch")?, &js.undefined(), args)?;
        let pending = js.call(&js.global_value("Promise")?, "resolve", &[result])?;
        let data = js.record(&[("hooks", self.hooks.clone()), ("timeout", timeout)])?;
        let discard = bind_callback(js, &data, move |[data, late, _]| {
            let result = cancel_response(js, &late, &js.get(&data, "hooks")?, js.get(&data, "timeout")?);
            match result {
                Ok(value) if !js.is_undefined(&value) => suppress(js, &value)?,
                Err(error) => js.caught(error)?,
                _ => js.undefined(),
            };
            Ok(js.undefined())
        })?;
        race_abort_discard(js, &pending, self.signal.clone(), ("MCP operation aborted", discard))
    }

    fn response(&self) -> JsResult<J> {
        let js = self.js;
        let response = js.get(&self.state, "response")?;
        if js.is_undefined(&response) {
            return Err(js.error("Error", "MCP HTTP fetch did not return a response"));
        }
        if js.equal(&js.get(&response, "body")?, &js.null()) {
            js.call(&self.lifetime, "dispose", &[])?;
            return Ok(response);
        }
        let body = super::body::stream(
            js,
            js.get(&response, "body")?,
            [
                js.get(&self.options, "maxTransportBytes")?,
                self.timeout()?,
                self.lifetime.clone(),
            ],
            self.hooks.clone(),
        )?;
        let init = js.record(&[
            ("status", js.get(&response, "status")?),
            ("statusText", js.get(&response, "statusText")?),
            ("headers", js.get(&response, "headers")?),
        ])?;
        js.new_instance("Response", &[body, init])
    }
}

async fn validate<J: Js>(js: J, scope: Scope<J>, [options, signal, url]: [J::Value; 3]) -> JsResult<J> {
    scope.checkpoint().await?;
    js.call(&signal, "throwIfAborted", &[])?;
    let callback = js.get(&options, "validateEndpoint")?;
    if !js.nullish(&callback) {
        let url = js.new_instance("URL", &[url])?;
        scope
            .wait_result(js.invoke(&callback, &options, &[url, signal]))
            .await?;
    }
    Ok(js.undefined())
}

fn redirect_init<J: Js>(js: J, previous: J::Value, update: &J::Value) -> JsResult<J> {
    let headers = if js.truthy(&js.get(update, "crossesOrigin")?) {
        js.new_instance("Headers", &[])?
    } else {
        js.new_instance("Headers", &[js.get(&previous, "headers")?])?
    };
    let get = js.truthy(&js.get(update, "switchToGet")?);
    if get {
        for key in ["content-length", "content-type"] {
            js.call(&headers, "delete", &[js.string(key)])?;
        }
    }
    let result = js.object()?;
    js.spread(&result, previous)?;
    js.set(&result, "redirect", &js.string("manual"))?;
    js.set(&result, "headers", &headers)?;
    if get {
        js.set(&result, "method", &js.string("GET"))?;
        js.set(&result, "body", &js.null())?;
    }
    Ok(result)
}

fn head<J: Js>(js: J, response: &J::Value, init: &J::Value) -> JsResult<J> {
    let status = js.get(response, "status")?;
    let opaque = js.equal(&js.get(response, "type")?, &js.string("opaqueredirect"));
    let location = js.call(&js.get(response, "headers")?, "get", &[js.string("location")])?;
    let method = js.get(init, "method")?;
    let class = js.global_value("ReadableStream")?;
    let streaming = js.type_of(&class) != Type::Undefined && js.is_instance(&js.get(init, "body")?, &class)?;
    let endpoint = if nonempty(js, &js.get(response, "url")?)? {
        facts(js, &js.new_instance("URL", &[js.get(response, "url")?])?)?
    } else {
        js.undefined()
    };
    let length = js.call(&js.get(response, "headers")?, "get", &[js.string("content-length")])?;
    let bytes = js.global_call("Number", &[length])?;
    js.record(&[
        ("status", status),
        ("opaque", js.boolean(opaque)),
        ("location", location),
        ("method", method),
        ("streaming", js.boolean(streaming)),
        ("endpoint", endpoint),
        ("bytes", bytes),
    ])
}
