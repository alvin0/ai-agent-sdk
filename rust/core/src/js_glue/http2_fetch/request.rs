use super::{Client, Js, JsResult, Scope, Type, exchange, fetch_failed};
use crate::js_glue::promise::promise;
use std::{cell::RefCell, rc::Rc};

pub(super) struct Request<J: Js> {
    client: Rc<Client<J>>,
    input: J::Value,
    init: J::Value,
    prepared: RefCell<J::Value>,
    lease: RefCell<J::Value>,
    response: RefCell<J::Value>,
    next: RefCell<J::Value>,
    failure: RefCell<J::Value>,
}

impl<J: Js> Request<J> {
    pub(super) fn new(client: Rc<Client<J>>, input: J::Value, init: J::Value) -> Rc<Self> {
        let js = client.js;
        Rc::new(Self {
            client,
            input,
            init,
            prepared: RefCell::new(js.undefined()),
            lease: RefCell::new(js.undefined()),
            response: RefCell::new(js.undefined()),
            next: RefCell::new(js.undefined()),
            failure: RefCell::new(js.undefined()),
        })
    }

    pub(super) async fn run(self: Rc<Self>, scope: Scope<J>) -> JsResult<J> {
        let js = self.client.js;
        let callbacks = self.callbacks()?;
        let config = js.record(&[
            ("closed", js.boolean(self.client.closed.get())),
            ("fallbackTtlMs", self.client.fallback_ttl.clone()),
        ])?;
        let result = scope
            .wait_result(js.call(
                &self.client.hooks,
                "task",
                &[js.string("http2.fetch"), config, callbacks],
            ))
            .await;
        let response = self.response.replace(js.undefined());
        result?;
        Ok(response)
    }

    fn callbacks(self: &Rc<Self>) -> JsResult<J> {
        let js = self.client.js;
        let callbacks = js.new_instance("Map", &[])?;
        for (name, callback) in [
            ("node.http2.url", Self::url as fn(&Self, J::Value) -> JsResult<J>),
            ("node.http2.remember", Self::remember),
            ("node.http2.cancel", Self::cancel),
            ("node.http2.next", Self::next),
            ("node.http2.redirect", Self::redirect),
            ("node.http2.raise", Self::raise),
        ] {
            let request = Rc::clone(self);
            let function = js.function(move |[value, _, _]| callback(&request, value))?;
            js.call(&callbacks, "set", &[js.string(name), function])?;
        }
        for (name, callback) in [
            (
                "node.http2.fallback",
                js.function({
                    let request = Rc::clone(self);
                    move |[ready, _, _]| promise(js, |scope| Rc::clone(&request).fallback(scope, ready))
                })?,
            ),
            (
                "node.http2.prepare",
                js.function({
                    let request = Rc::clone(self);
                    move |_| promise(js, |scope| Rc::clone(&request).prepare(scope))
                })?,
            ),
            (
                "node.http2.acquire",
                js.function({
                    let request = Rc::clone(self);
                    move |_| promise(js, |scope| Rc::clone(&request).acquire(scope))
                })?,
            ),
            (
                "node.http2.exchange",
                js.function({
                    let request = Rc::clone(self);
                    move |[redirected, _, _]| promise(js, |scope| Rc::clone(&request).exchange(scope, redirected))
                })?,
            ),
        ] {
            js.call(&callbacks, "set", &[js.string(name), callback])?;
        }
        Ok(callbacks)
    }

    fn prepared(&self, key: &str) -> JsResult<J> {
        self.client.js.get(&self.prepared.borrow().clone(), key)
    }

    fn url(&self, ready: J::Value) -> JsResult<J> {
        let js = self.client.js;
        let url = if js.truthy(&ready) {
            self.prepared("url")?
        } else {
            self.input_url()?
        };
        let origin = self.origin(&url)?;
        let until = self
            .client
            .cooldowns
            .borrow()
            .get(&origin)
            .map_or_else(|| js.undefined(), |entry| js.number(entry.until));
        js.record(&[
            ("protocol", js.get(&url, "protocol")?),
            ("until", until),
            ("now", js.number(self.client.now()?)),
        ])
    }

    fn input_url(&self) -> JsResult<J> {
        let js = self.client.js;
        let constructor = js.global_value("URL")?;
        if js.is_instance(&self.input, &constructor)? {
            return Ok(self.input.clone());
        }
        let input = if js.type_of(&self.input) == Type::String {
            self.input.clone()
        } else {
            js.get(&self.input, "url")?
        };
        js.construct(&constructor, &[input])
    }

    fn origin(&self, url: &J::Value) -> JsResult<J, String> {
        let js = self.client.js;
        Ok(js.text(&js.get(url, "origin")?).unwrap_or_default())
    }

    async fn prepare(self: Rc<Self>, scope: Scope<J>) -> JsResult<J> {
        let js = self.client.js;
        let pending = js.call(
            &self.client.hooks,
            "prepareRequest",
            &[self.input.clone(), self.init.clone()],
        );
        self.prepared.replace(scope.wait_result(pending).await?);
        Ok(js.undefined())
    }

    async fn fallback(self: Rc<Self>, scope: Scope<J>, ready: J::Value) -> JsResult<J> {
        let js = self.client.js;
        let pending = if js.truthy(&ready) {
            let stream = self.prepared("stream")?;
            let body = if js.nullish(&stream) {
                self.prepared("bytes")?
            } else {
                stream.clone()
            };
            let init = js.record(&[
                ("method", self.prepared("method")?),
                ("headers", self.prepared("headers")?),
                ("signal", self.prepared("signal")?),
                ("redirect", self.prepared("redirect")?),
            ])?;
            if !js.is_undefined(&body) {
                js.define(&init, "body", &body)?;
            }
            if !js.is_undefined(&stream) {
                js.define(&init, "duplex", &js.string("half"))?;
            }
            self.client.fallback(&[self.prepared("url")?, init])
        } else {
            self.client.fallback(&[self.input.clone(), self.init.clone()])
        };
        self.response.replace(scope.wait_result(pending).await?);
        Ok(js.undefined())
    }

    async fn acquire(self: Rc<Self>, scope: Scope<J>) -> JsResult<J> {
        let js = self.client.js;
        let signal = self.prepared("signal")?;
        let origin = js.get(&self.prepared("url")?, "origin")?;
        let pending = js.call(&self.client.pool, "acquire", &[origin, signal.clone()]);
        match scope.wait_result(pending).await {
            Ok(lease) => {
                self.lease.replace(lease);
                Ok(js.null())
            }
            Err(error) => {
                let error = js.caught(error)?;
                let failure = if js.truthy(&js.get(&signal, "aborted")?) {
                    "aborted"
                } else if self.client.closed.get()
                    || js.is_instance(&error, &js.get(&self.client.hooks, "Http2ClosedError")?)?
                {
                    "closed"
                } else if js.is_instance(&error, &js.get(&self.client.hooks, "Http2UnsupportedError")?)? {
                    "unsupported"
                } else {
                    "connect"
                };
                js.record(&[("failure", js.string(failure))])
            }
        }
    }

    fn remember(&self, ttl: J::Value) -> JsResult<J> {
        let origin = self.origin(&self.prepared("url")?)?;
        self.client
            .remember(origin, self.client.js.numeric(&ttl).unwrap_or_default())
    }

    async fn exchange(self: Rc<Self>, scope: Scope<J>, redirected: J::Value) -> JsResult<J> {
        let js = self.client.js;
        let stream = js.boolean(!js.is_undefined(&self.prepared("stream")?));
        let lease = self.lease.borrow().clone();
        let prepared = self.prepared.borrow().clone();
        let result = scope
            .wait_result(exchange::send(&self.client, lease, prepared, redirected))
            .await;
        match result {
            Ok(response) => {
                self.response.replace(response.clone());
                js.record(&[
                    ("method", self.prepared("method")?),
                    ("stream", stream),
                    ("status", js.get(&response, "status")?),
                    ("redirect", self.prepared("redirect")?),
                    (
                        "location",
                        js.call(&js.get(&response, "headers")?, "get", &[js.string("location")])?,
                    ),
                ])
            }
            Err(error) => {
                let error = js.caught(error)?;
                self.failure.replace(error.clone());
                let cause = js.opt_get(&error, "cause")?;
                let code = cause_detail(js, &cause, "code")?;
                let message = cause_detail(js, &cause, "message")?;
                js.record(&[
                    ("failed", js.boolean(true)),
                    ("stream", stream),
                    ("aborted", js.get(&self.prepared("signal")?, "aborted")?),
                    ("reason", js.string(&format!("{code} {message}"))),
                ])
            }
        }
    }

    fn cancel(&self, _: J::Value) -> JsResult<J> {
        let js = self.client.js;
        let body = js.get(&self.response.borrow().clone(), "body")?;
        if js.nullish(&body) {
            return Ok(js.undefined());
        }
        let pending = js.call(&body, "cancel", &[])?;
        js.call(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])
    }

    fn next(&self, location: J::Value) -> JsResult<J> {
        let js = self.client.js;
        let url = self.prepared("url")?;
        let next = js.new_instance("URL", &[location, url.clone()])?;
        self.next.replace(next.clone());
        Ok(js.boolean(self.origin(&next)? != self.origin(&url)?))
    }

    fn redirect(&self, plan: J::Value) -> JsResult<J> {
        let js = self.client.js;
        let headers = js.new_instance("Headers", &[self.prepared("headers")?])?;
        for name in js.elements(&js.get(&plan, "remove")?)? {
            js.call(&headers, "delete", &[name])?;
        }
        let prepared = js.object()?;
        js.spread(&prepared, self.prepared.borrow().clone())?;
        js.set(&prepared, "url", &self.next.borrow().clone())?;
        js.set(&prepared, "headers", &headers)?;
        if js.truthy(&js.get(&plan, "toGet")?) {
            js.set(&prepared, "method", &js.string("GET"))?;
            js.set(&prepared, "bytes", &js.undefined())?;
        }
        js.set(&prepared, "stream", &js.undefined())?;
        self.prepared.replace(prepared);
        Ok(js.undefined())
    }

    fn raise(&self, details: J::Value) -> JsResult<J> {
        let js = self.client.js;
        let failure = js.get(&details, "failure")?;
        let cause = match js.text(&failure).as_deref() {
            Some("aborted") => return Err(js.throw(js.get(&self.prepared("signal")?, "reason")?)),
            Some("stored") => return Err(js.throw(self.failure.borrow().clone())),
            Some("closed") => js.construct(&js.get(&self.client.hooks, "Http2ClosedError")?, &[])?,
            _ => js.new_instance("Error", &[js.get(&details, "message")?])?,
        };
        Err(js.throw(fetch_failed(js, cause)?))
    }
}

fn cause_detail<J: Js>(js: J, cause: &J::Value, key: &str) -> JsResult<J, String> {
    let value = js.opt_get(cause, key)?;
    if js.nullish(&value) {
        return Ok(String::new());
    }
    Ok(js.text(&js.global_call("String", &[value])?).unwrap_or_default())
}
