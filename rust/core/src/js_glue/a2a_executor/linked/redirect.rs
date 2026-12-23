use super::{Js, JsResult, invoke, policy};
use crate::js_glue::{
    Type,
    callback::{bind_callback, call_value},
    promise::{Scope, promise, race_abort_discard},
};
use std::slice::from_ref;

pub(super) fn open<J: Js>(js: J, fetch: J::Value, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let input = js.get(args, "1")?;
    let init = js.get(args, "2")?;
    let options = js.get(args, "3")?;
    promise(js, |scope| {
        Request {
            js,
            fetch,
            options,
            hooks,
        }
        .follow(scope, input, init)
    })
}

struct Request<J: Js> {
    js: J,
    fetch: J::Value,
    options: J::Value,
    hooks: J::Value,
}

impl<J: Js> Request<J> {
    async fn follow(self, scope: Scope<J>, original: J::Value, init: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut input = original.clone();
        let url = if js.type_of(&input) == Type::String || js.is_instance(&input, &js.global_value("URL")?)? {
            js.call(&input, "toString", &[])?
        } else {
            js.get(&input, "url")?
        };
        let mut url = self.validate(url)?;
        let mut request = js.object()?;
        js.spread(&request, init)?;
        js.set(&request, "signal", &js.get(&self.options, "signal")?)?;
        js.set(&request, "redirect", &js.string("manual"))?;
        let mut hop = 0.0;
        loop {
            js.call(&js.get(&self.options, "signal")?, "throwIfAborted", &[])?;
            let reply = call_value(js, &scope, "a2a.fetchEndpoint", || {
                self.fetch(input.clone(), request.clone())
            })
            .await?;
            let action = self.plan(&reply, &url, hop)?;
            if js.equal(&action, &js.null()) {
                return Ok(reply);
            }
            let timeout = js.get(&self.options, "teardownTimeoutMs")?;
            scope.wait_result(cancel(js, &reply, &self.hooks, timeout)).await?;
            let error = js.get(&action, "error")?;
            if !js.is_undefined(&error) {
                return Err(js.throw(js.new_instance("Error", &[error])?));
            }
            let location = js.new_instance("URL", &[js.get(&action, "location")?, url.clone()])?;
            let next = self.validate(location)?;
            let crosses = !js.equal(&js.get(&next, "origin")?, &js.get(&url, "origin")?);
            request = redirect_init(js, request, &original, (js.get(&reply, "status")?, crosses))?;
            input = next.clone();
            url = next;
            hop += 1.0;
        }
    }

    fn validate(&self, url: J::Value) -> JsResult<J> {
        self.js.call(&self.options, "validateEndpoint", &[url])
    }

    fn fetch(&self, input: J::Value, init: J::Value) -> JsResult<J> {
        let js = self.js;
        let reply = js.invoke(&self.fetch, &js.undefined(), &[input, init])?;
        let pending = js.call(&js.global_value("Promise")?, "resolve", &[reply])?;
        let signal = js.get(&self.options, "signal")?;
        let cancellation = js.combine_abort_signals(from_ref(&signal))?;
        let cleanup_state = js.record(&[("hooks", self.hooks.clone()), ("options", self.options.clone())])?;
        let discard = bind_callback(js, &cleanup_state, move |[data, response, _]| {
            let options = js.get(&data, "options")?;
            let outcome = cancel(
                js,
                &response,
                &js.get(&data, "hooks")?,
                js.get(&options, "teardownTimeoutMs")?,
            );
            match outcome {
                Ok(value) if !js.is_undefined(&value) => suppress(js, &value)?,
                Err(error) => js.caught(error)?,
                _ => js.undefined(),
            };
            Ok(js.undefined())
        })?;
        race_abort_discard(js, &pending, cancellation, ("A2A operation aborted", discard))
    }

    fn plan(&self, response: &J::Value, url: &J::Value, hop: f64) -> JsResult<J> {
        let js = self.js;
        let followed = js.equal(&js.get(response, "redirected")?, &js.boolean(true))
            || js.equal(&js.get(response, "type")?, &js.string("opaqueredirect"))
            || (js.truthy(&js.get(&js.get(response, "url")?, "length")?)
                && !js.equal(&js.get(response, "url")?, &js.get(url, "href")?));
        let status = js.get(response, "status")?;
        let allowed = js.get(&self.options, "allowRedirects")?;
        let location = js.call(&js.get(response, "headers")?, "get", &[js.string("location")])?;
        policy(
            js,
            "redirect",
            &[js.record(&[
                ("followed", js.boolean(followed)),
                ("status", status),
                ("hop", js.number(hop)),
                ("allowed", allowed),
                ("location", location),
            ])?],
        )
    }
}

fn redirect_init<J: Js>(
    js: J,
    previous: J::Value,
    original: &J::Value,
    (status, crosses): (J::Value, bool),
) -> JsResult<J> {
    let is_request = instance(js, original, "Request")?;
    let request = if is_request { original.clone() } else { js.undefined() };
    let input_method = js.opt_get(&request, "method")?;
    let mut method = js.get(&previous, "method")?;
    if js.nullish(&method) {
        method = if js.nullish(&input_method) {
            js.string("GET")
        } else {
            input_method
        };
    }
    let method = js.call(&method, "toUpperCase", &[])?;
    let streaming = (is_request && !js.equal(&js.get(&request, "body")?, &js.null()))
        || instance(js, &js.get(&previous, "body")?, "ReadableStream")?;
    let facts = js.record(&[
        ("status", status),
        ("method", method),
        ("streaming", js.boolean(streaming)),
    ])?;
    let decision = policy(js, "redirectMethod", &[facts])?;
    let error = js.get(&decision, "error")?;
    if !js.is_undefined(&error) {
        return Err(js.throw(js.new_instance("Error", &[error])?));
    }
    let get = js.equal(&js.get(&decision, "get")?, &js.boolean(true));
    let mut source = js.get(&previous, "headers")?;
    if js.nullish(&source) {
        source = js.opt_get(&request, "headers")?;
    }
    let headers = if crosses {
        js.new_instance("Headers", &[])?
    } else {
        js.new_instance("Headers", &[source])?
    };
    if get {
        for name in ["content-length", "content-type"] {
            js.call(&headers, "delete", &[js.string(name)])?;
        }
    }
    let init = js.object()?;
    js.spread(&init, previous)?;
    js.set(&init, "redirect", &js.string("manual"))?;
    js.set(&init, "headers", &headers)?;
    if get {
        js.set(&init, "method", &js.string("GET"))?;
        js.set(&init, "body", &js.null())?;
    }
    Ok(init)
}

fn instance<J: Js>(js: J, value: &J::Value, class: &'static str) -> JsResult<J, bool> {
    let constructor = js.global_value(class)?;
    Ok(!js.is_undefined(&constructor) && js.is_instance(value, &constructor)?)
}

fn cancel<J: Js>(js: J, response: &J::Value, hooks: &J::Value, timeout: J::Value) -> JsResult<J> {
    if js.equal(&js.get(response, "body")?, &js.null()) {
        return Ok(js.undefined());
    }
    let pending = js.call(&js.get(response, "body")?, "cancel", &[])?;
    invoke(js, hooks, "waitForSettlement", &[suppress(js, &pending)?, timeout])
}

fn suppress<J: Js>(js: J, pending: &J::Value) -> JsResult<J> {
    js.call(pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])
}
