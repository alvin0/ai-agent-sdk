mod exchange;
mod request;

use super::{
    Js, JsResult, Type,
    promise::{Scope, promise},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

pub(super) fn open<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let replaced = js.global_value("fetch")?;
    let fallback = js.get(&options, "fallback")?;
    let resolved = resolve_limits(js, &options, &hooks)?;
    let pool = js.construct(&js.get(&hooks, "Http2SessionPool")?, std::slice::from_ref(&resolved))?;
    let client = Rc::new(Client {
        js,
        hooks,
        pool,
        fallback,
        replaced,
        fetch_ref: RefCell::default(),
        fallback_receiver: RefCell::default(),
        fallback_ttl: js.get(&resolved, "fallbackTtlMs")?,
        body_timeout: js.get(&resolved, "bodyTimeoutMs")?,
        closed: Cell::default(),
        cooldowns: RefCell::default(),
    });
    let state = Rc::clone(&client);
    let fetch = js.function(move |[input, init, _]| {
        let request = request::Request::new(Rc::clone(&state), input, init);
        promise(js, |scope| request.run(scope))
    })?;
    let close = Rc::clone(&client);
    js.set(
        &fetch,
        "close",
        &js.function(move |_| {
            let close = Rc::clone(&close);
            promise(js, move |_| async move { close.close() })
        })?,
    )?;
    for (property, value) in [("name", js.string("fetchImpl")), ("length", js.number(2.0))] {
        let descriptor = js.record(&[("value", value), ("configurable", js.boolean(true))])?;
        js.call(
            &js.global_value("Object")?,
            "defineProperty",
            &[fetch.clone(), js.string(property), descriptor],
        )?;
    }
    let reference = js.new_instance("WeakRef", std::slice::from_ref(&fetch))?;
    if !js.nullish(&client.fallback) {
        let receiver = fallback_receiver(js, &reference)?;
        client.fallback_receiver.replace(Some(receiver));
    }
    client.fetch_ref.replace(Some(reference));
    js.call(&js.global_value("Object")?, "freeze", &[fetch])
}

fn resolve_limits<J: Js>(js: J, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let tls = js.get(options, "tls")?;
    js.get(options, "fallback")?;
    let limits = js.object()?;
    js.copy_except(&limits, options, &["tls", "fallback"])?;
    for value in js.elements(&js.call(&js.global_value("Object")?, "keys", std::slice::from_ref(&limits))?)? {
        let Some(key) = js.text(&value) else { continue };
        if let Some(number) = js.numeric(&js.get(&limits, &key)?)
            && !number.is_finite()
        {
            let text = js.global_call("String", &[js.number(number)])?;
            js.set(&limits, &key, &text)?;
        }
    }
    let resolved = js.call(hooks, "policy", &[js.string("http2.limits"), limits])?;
    if !js.is_undefined(&tls) {
        js.set(&resolved, "connect", &tls)?;
    }
    Ok(resolved)
}

fn fallback_receiver<J: Js>(js: J, reference: &J::Value) -> JsResult<J> {
    let transport = reference.clone();
    let fetch = js.function(move |[input, init, _]| {
        let transport = js.call(&transport, "deref", &[])?;
        js.invoke(&transport, &js.undefined(), &[input, init])
    })?;
    let transport = reference.clone();
    let close = js.function(move |_| {
        let transport = js.call(&transport, "deref", &[])?;
        js.call(&transport, "close", &[])
    })?;
    js.record(&[("fetch", fetch), ("close", close)])
}

struct Cooldown<J: Js> {
    until: f64,
    timer: J::Value,
}

struct Client<J: Js> {
    js: J,
    hooks: J::Value,
    pool: J::Value,
    fallback: J::Value,
    replaced: J::Value,
    fetch_ref: RefCell<Option<J::Value>>,
    fallback_receiver: RefCell<Option<J::Value>>,
    fallback_ttl: J::Value,
    body_timeout: J::Value,
    closed: Cell<bool>,
    cooldowns: RefCell<HashMap<String, Cooldown<J>>>,
}

impl<J: Js> Client<J> {
    fn close(&self) -> JsResult<J> {
        let js = self.js;
        self.closed.set(true);
        for cooldown in self.cooldowns.take().into_values() {
            js.clear_timer(cooldown.timer)?;
        }
        js.call(&self.pool, "close", &[])
    }

    fn fallback(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let mut fetch = self.fallback.clone();
        if js.nullish(&fetch) {
            fetch = js.global_value("fetch")?;
            let reference = self.fetch_ref.borrow().clone();
            if let Some(reference) = reference
                && js.equal(&fetch, &js.call(&reference, "deref", &[])?)
            {
                fetch = self.replaced.clone();
            }
            return js.invoke(&fetch, &js.undefined(), args);
        }
        let receiver = self
            .fallback_receiver
            .borrow()
            .clone()
            .unwrap_or_else(|| js.undefined());
        js.invoke(&fetch, &receiver, args)
    }

    fn now(&self) -> JsResult<J, f64> {
        Ok(self
            .js
            .numeric(&self.js.call(&self.js.global_value("Date")?, "now", &[])?)
            .unwrap_or_default())
    }

    fn remember(self: &Rc<Self>, origin: String, ttl: f64) -> JsResult<J> {
        let js = self.js;
        let prior = self.cooldowns.borrow_mut().remove(&origin);
        if let Some(prior) = prior {
            js.clear_timer(prior.timer)?;
        }
        let until = self.now()? + ttl;
        let client = Rc::downgrade(self);
        let key = origin.clone();
        let expire = js.function(move |_| {
            if let Some(client) = client.upgrade() {
                client.expire(&key)?;
            }
            Ok(js.undefined())
        })?;
        let timer = js.timer(ttl.min(2_147_483_647.0), &expire)?;
        js.call(&timer, "unref", &[])?;
        self.cooldowns.borrow_mut().insert(origin, Cooldown { until, timer });
        Ok(js.undefined())
    }

    fn expire(self: &Rc<Self>, key: &str) -> JsResult<J> {
        let until = self.cooldowns.borrow().get(key).map_or(0.0, |entry| entry.until);
        let remaining = until - self.now()?;
        if remaining > 0.0 {
            return self.remember(key.to_owned(), remaining);
        }
        self.cooldowns.borrow_mut().remove(key);
        Ok(self.js.undefined())
    }
}

fn fetch_failed<J: Js>(js: J, cause: J::Value) -> JsResult<J> {
    js.new_instance(
        "TypeError",
        &[js.string("fetch failed"), js.record(&[("cause", cause)])?],
    )
}
