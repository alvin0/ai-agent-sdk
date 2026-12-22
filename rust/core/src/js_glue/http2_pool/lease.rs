use super::{Deferred, Js, JsResult, Pool, Session};
use std::{cell::Cell, rc::Rc};

struct Lease<J: Js> {
    pool: Rc<Pool<J>>,
    session: Rc<Session<J>>,
    held: Cell<bool>,
    released: Cell<bool>,
}

impl<J: Js> Pool<J> {
    pub(super) fn lease(self: &Rc<Self>, session: Rc<Session<J>>) -> JsResult<J> {
        let js = self.js;
        let obj = js.record(&[("session", session.session.clone())])?;
        let state = Rc::new(Lease {
            pool: Rc::clone(self),
            session,
            held: Cell::new(true),
            released: Cell::default(),
        });
        for action in ["unhold", "hold", "release"] {
            let lease = Rc::clone(&state);
            js.define(&obj, action, &js.function(move |_| lease.act(action))?)?;
        }
        Ok(obj)
    }
}

impl<J: Js> Lease<J> {
    fn act(&self, action: &str) -> JsResult<J> {
        let js = self.pool.js;
        if self.released.get() {
            return Ok(js.undefined());
        }
        match action {
            "hold" if !self.held.replace(true) => self.session.hold()?,
            "unhold" if self.held.replace(false) => self.session.unhold()?,
            "release" => {
                self.released.set(true);
                if self.held.replace(false) {
                    self.session.unhold()?;
                }
                self.pool.release_slot(&self.session)?;
            }
            _ => (),
        }
        Ok(js.undefined())
    }
}

impl<J: Js> Session<J> {
    pub(super) fn remote_capacity(&self) -> JsResult<J> {
        let js = self.js;
        js.get(&js.get(&self.session, "remoteSettings")?, "maxConcurrentStreams")
    }

    pub(super) fn destroyed(&self) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.get(&self.session, "destroyed")?))
    }

    pub(super) fn retain(&self) -> JsResult<J, ()> {
        self.active.set(self.active.get().saturating_add(1));
        self.clear_idle()?;
        self.hold()
    }

    fn hold(&self) -> JsResult<J, ()> {
        let holds = self.holds.get();
        self.holds.set(holds.saturating_add(1));
        if holds == 0 && !self.destroyed()? {
            self.js.call(&self.session, "ref", &[])?;
        }
        Ok(())
    }

    pub(super) fn unhold(&self) -> JsResult<J, ()> {
        let holds = self.holds.get().saturating_sub(1);
        self.holds.set(holds);
        if holds == 0 && !self.closing_keeps_alive.get() && !self.destroyed()? {
            self.js.call(&self.session, "unref", &[])?;
        }
        Ok(())
    }

    pub(super) fn clear_idle(&self) -> JsResult<J, ()> {
        if let Some(timer) = self.idle.take() {
            self.js.clear_timer(timer)?;
        }
        Ok(())
    }

    pub(super) fn close(self: &Rc<Self>, keep_alive: bool) -> JsResult<J> {
        let js = self.js;
        self.open.set(false);
        self.clear_idle()?;
        let resolved = || js.call(&js.global_value("Promise")?, "resolve", &[]);
        if self.destroyed()? {
            return resolved();
        }
        if keep_alive {
            self.closing_keeps_alive.set(true);
            js.call(&self.session, "ref", &[])?;
        }
        if let Some(pending) = self.closing.borrow().clone() {
            return Ok(pending);
        }
        if js.truthy(&js.get(&self.session, "connecting")?) {
            js.call(&self.session, "destroy", &[])?;
            return resolved();
        }
        let Deferred { promise, resolve, .. } = Deferred::new(js)?;
        self.closing.replace(Some(promise.clone()));
        let state = Rc::clone(self);
        let complete = js.function(move |_| {
            state.closing_keeps_alive.set(false);
            if !state.destroyed()? {
                js.call(&state.session, "unref", &[])?;
            }
            js.invoke(&resolve, &js.undefined(), &[])
        })?;
        js.call(&self.session, "close", &[complete])?;
        Ok(promise)
    }
}
