mod connect;
mod lease;

use super::{
    Js, JsResult,
    promise::{Deferred, Scope, promise},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

pub(super) fn open<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let pool = Rc::new(Pool {
        js,
        options,
        hooks,
        origins: RefCell::default(),
        order: RefCell::default(),
        limits: RefCell::default(),
        closed: Cell::default(),
        closing: RefCell::default(),
    });
    let state = Rc::clone(&pool);
    let acquire =
        js.function(move |[origin, signal, _]| promise(js, |scope| Rc::clone(&state).acquire(scope, origin, signal)))?;
    let close = js.function(move |_| promise(js, |scope| Rc::clone(&pool).close(scope)))?;
    js.record(&[("acquire", acquire), ("close", close)])
}

struct Pool<J: Js> {
    js: J,
    options: J::Value,
    hooks: J::Value,
    origins: RefCell<HashMap<String, Vec<Rc<Session<J>>>>>,
    order: RefCell<Vec<String>>,
    limits: RefCell<HashMap<String, J::Value>>,
    closed: Cell<bool>,
    closing: RefCell<Option<J::Value>>,
}

struct Session<J: Js> {
    js: J,
    key: String,
    session: J::Value,
    ready: J::Value,
    settled: Cell<bool>,
    active: Cell<u32>,
    holds: Cell<u32>,
    idle: RefCell<Option<J::Value>>,
    open: Cell<bool>,
    closing: RefCell<Option<J::Value>>,
    closing_keeps_alive: Cell<bool>,
}

impl<J: Js> Pool<J> {
    async fn acquire(self: Rc<Self>, scope: Scope<J>, origin: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let key = js.text(&js.stringify(origin.clone())?).unwrap_or_default();
        loop {
            if self.closed.get() {
                let error = js.construct(&js.get(&self.hooks, "Http2ClosedError")?, &[])?;
                return Err(js.throw(error));
            }
            js.opt_call(&signal, "throwIfAborted", &[])?;
            let session = match self.pick(&key)? {
                Some(session) => session,
                None => self.open_session(&key, &origin)?,
            };
            session.retain()?;
            let waiting = if js.is_undefined(&signal) {
                Ok(session.ready.clone())
            } else {
                self.abortable(&session.ready, &signal)
            };
            let result = scope
                .wait_result(waiting)
                .await
                .and_then(|_| js.opt_call(&signal, "throwIfAborted", &[]));
            if let Err(error) = result {
                session.unhold()?;
                self.release_slot(&session)?;
                return Err(error);
            }
            if session.open.get() && f64::from(session.active.get()) <= self.capacity(&session)? {
                return self.lease(session);
            }
            session.unhold()?;
            self.release_slot(&session)?;
        }
    }

    async fn close(self: Rc<Self>, scope: Scope<J>) -> JsResult<J> {
        let js = self.js;
        let closing = self.closing.borrow().clone();
        if let Some(pending) = closing {
            return scope.wait_result(Ok(pending)).await;
        }
        self.closed.set(true);
        let mut origins = self.origins.take();
        let all = self
            .order
            .take()
            .iter()
            .filter_map(|key| origins.remove(key))
            .flatten()
            .collect::<Vec<_>>();
        self.limits.borrow_mut().clear();
        let closing = all
            .iter()
            .map(|session| session.close(true))
            .collect::<JsResult<J, Vec<_>>>()?;
        let promise = js.call(&js.global_value("Promise")?, "all", &[js.array(&closing)?])?;
        let pending = js.call(&promise, "then", &[js.function(move |_| Ok(js.undefined()))?])?;
        self.closing.replace(Some(pending.clone()));
        scope.wait_result(Ok(pending)).await
    }

    fn pick(&self, key: &str) -> JsResult<J, Option<Rc<Session<J>>>> {
        let candidates = self.origins.borrow().get(key).cloned().unwrap_or_default();
        for candidate in candidates {
            if candidate.open.get()
                && crate::node::http2_settings::room(candidate.active.get(), self.capacity(&candidate)?)
            {
                return Ok(Some(candidate));
            }
        }
        Ok(None)
    }

    fn capacity(&self, session: &Session<J>) -> JsResult<J, f64> {
        let js = self.js;
        let remote = if session.settled.get() {
            session.remote_capacity()?
        } else {
            self.limits
                .borrow()
                .get(&session.key)
                .cloned()
                .unwrap_or_else(|| js.undefined())
        };
        let limits = js.record(&[
            ("max", js.get(&self.options, "maxStreamsPerSession")?),
            ("remote", remote),
        ])?;
        let capacity = js.call(&self.hooks, "policy", &[js.string("http2.capacity"), limits])?;
        Ok(js.numeric(&capacity).unwrap_or_default())
    }

    fn open_session(self: &Rc<Self>, key: &str, origin: &J::Value) -> JsResult<J, Rc<Session<J>>> {
        let js = self.js;
        let options = js.get(&self.options, "connect")?;
        let options = if js.nullish(&options) { js.object()? } else { options };
        let socket = self.connect_socket(origin, options)?;
        let ready = self.when_connected(origin, &socket)?;
        let session = Rc::new(Session {
            js,
            key: key.to_owned(),
            session: socket,
            ready,
            settled: Cell::default(),
            active: Cell::default(),
            holds: Cell::default(),
            idle: RefCell::default(),
            open: Cell::new(true),
            closing: RefCell::default(),
            closing_keeps_alive: Cell::default(),
        });
        self.watch(&session)?;
        let mut origins = self.origins.borrow_mut();
        let sessions = origins.entry(key.into()).or_insert_with(|| {
            self.order.borrow_mut().push(key.into());
            Vec::new()
        });
        sessions.push(Rc::clone(&session));
        Ok(session)
    }

    fn connect_socket(&self, origin: &J::Value, options: J::Value) -> JsResult<J> {
        use crate::observability::companion::dispatch;
        use serde_json::{Value, json};

        let js = self.js;
        let connect = js.get(&self.hooks, "connect")?;
        let mut result = None;
        let effect = dispatch("storage.effect", &json!("http2.connect"), &mut |_, _| {
            result = Some(js.invoke(&connect, &js.undefined(), &[origin.clone(), options.clone()]));
            Ok(Value::Null)
        });
        match result {
            Some(result) => result,
            None => Err(js.error(
                "Error",
                &effect
                    .err()
                    .map_or_else(|| "HTTP/2 connection effect was omitted".into(), |fault| fault.message),
            )),
        }
    }

    fn watch(self: &Rc<Self>, session: &Rc<Session<J>>) -> JsResult<J, ()> {
        let js = self.js;
        let state = Rc::downgrade(self);
        let held = Rc::downgrade(session);
        let settings = js.function(move |[settings, _, _]| {
            if let Some((pool, session)) = state.upgrade().zip(held.upgrade()) {
                pool.settings(&session, &settings)?;
            }
            Ok(js.undefined())
        })?;
        js.call(&session.session, "on", &[js.string("remoteSettings"), settings])?;
        js.call(&session.ready, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        for name in ["goaway", "close", "error"] {
            self.watch_drop(session, name)?;
        }
        Ok(())
    }

    fn watch_drop(self: &Rc<Self>, session: &Rc<Session<J>>, name: &'static str) -> JsResult<J, ()> {
        let js = self.js;
        let pool = Rc::downgrade(self);
        let session_ref = Rc::downgrade(session);
        let drop = js.function(move |_| {
            if let Some((pool, session)) = pool.upgrade().zip(session_ref.upgrade()) {
                pool.drop_session(&session, name == "close")?;
            }
            Ok(js.undefined())
        })?;
        js.call(&session.session, "on", &[js.string(name), drop])?;
        Ok(())
    }

    fn settings(&self, session: &Session<J>, settings: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        session.settled.set(true);
        if session.open.get() && !self.closed.get() {
            let limit = js.get(settings, "maxConcurrentStreams")?;
            if !js.is_undefined(&limit) {
                self.limits.borrow_mut().insert(session.key.clone(), limit);
            }
        }
        Ok(())
    }

    fn release_slot(&self, session: &Rc<Session<J>>) -> JsResult<J, ()> {
        let js = self.js;
        session.active.set(session.active.get().saturating_sub(1));
        if session.active.get() > 0 || session.destroyed()? {
            return Ok(());
        }
        if !session.open.get() {
            session.close(false)?;
            return Ok(());
        }
        let state = Rc::clone(session);
        let close = js.function(move |_| {
            state.close(false)?;
            Ok(js.undefined())
        })?;
        let delay = js.get(&self.options, "idleTimeoutMs")?;
        let timer = js.global_call("setTimeout", &[close, delay])?;
        session.idle.replace(Some(timer.clone()));
        js.call(&timer, "unref", &[])?;
        Ok(())
    }

    fn drop_session(&self, session: &Rc<Session<J>>, closed: bool) -> JsResult<J, ()> {
        session.open.set(false);
        session.clear_idle()?;
        if session.active.get() == 0 {
            session.close(false)?;
        }
        if !closed && !session.destroyed()? {
            return Ok(());
        }
        let mut origins = self.origins.borrow_mut();
        if let Some(sessions) = origins.get_mut(&session.key) {
            sessions.retain(|candidate| !Rc::ptr_eq(candidate, session));
            if sessions.is_empty() {
                origins.remove(&session.key);
                self.order.borrow_mut().retain(|key| key != &session.key);
                self.limits.borrow_mut().remove(&session.key);
            }
        }
        Ok(())
    }

    fn abortable(&self, pending: &J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let Deferred {
            promise,
            resolve,
            reject,
        } = Deferred::new(js)?;
        let (caller, reject_abort) = (signal.clone(), reject.clone());
        let abort = js.function(move |_| js.invoke(&reject_abort, &js.undefined(), &[js.get(&caller, "reason")?]))?;
        js.listen(signal, &abort)?;
        let signal = signal.clone();
        let cleanup = js.function(move |_| {
            js.unlisten(&signal, &abort)?;
            Ok(js.undefined())
        })?;
        let settled = js.call(pending, "then", &[resolve, reject])?;
        js.call(&settled, "finally", &[cleanup])?;
        Ok(promise)
    }
}
