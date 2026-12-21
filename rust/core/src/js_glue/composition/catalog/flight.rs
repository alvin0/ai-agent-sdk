use super::{Catalog, Entry, Js, JsResult};
use crate::js_glue::promise::{Deferred, settle};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(super) struct Flight<J: Js> {
    controller: J::Value,
    task: J::Value,
    waiters: Cell<usize>,
    settled: Cell<bool>,
}

impl<J: Js> Flight<J> {
    pub(super) fn start(js: J, entry: &Entry<J>, controller: J::Value, task: J::Value) -> JsResult<J, Rc<Self>> {
        let flight = Rc::new(Self {
            controller,
            task,
            waiters: Cell::new(0),
            settled: Cell::new(false),
        });
        entry.borrow_mut().flight = Some(Rc::clone(&flight));
        let weak_entry = Rc::downgrade(entry);
        let weak_flight = Rc::downgrade(&flight);
        let clear = js.function(move |_| {
            let Some(flight) = weak_flight.upgrade() else {
                return Ok(js.undefined());
            };
            flight.settled.set(true);
            if let Some(entry) = weak_entry.upgrade() {
                clear_entry(&entry, &flight);
            }
            Ok(js.undefined())
        })?;
        js.call(&flight.task, "then", &[clear.clone(), clear])?;
        Ok(flight)
    }

    pub(super) fn join(self: &Rc<Self>, catalog: &Catalog<J>, signal: J::Value) -> JsResult<J> {
        let js = catalog.js;
        let deferred = Deferred::new(js)?;
        let waiter = Rc::new(RefCell::new(Some(Waiter {
            flight: Rc::clone(self),
            resolve: deferred.resolve,
            reject: deferred.reject,
            release: js.undefined(),
        })));
        self.waiters.set(self.waiters.get() + 1);
        let register = || {
            attach_abort(catalog, &waiter, signal)?;
            let success = reaction(js, Rc::clone(&waiter), false)?;
            let failure = reaction(js, Rc::clone(&waiter), true)?;
            js.call(&self.task, "then", &[success, failure])?;
            Ok(())
        };
        if let Err(error) = register() {
            finish(js, &waiter, Err(error));
        }
        Ok(deferred.promise)
    }
}

fn clear_entry<J: Js>(entry: &Entry<J>, flight: &Rc<Flight<J>>) {
    let mut entry = entry.borrow_mut();
    if entry.flight.as_ref().is_some_and(|active| Rc::ptr_eq(active, flight)) {
        entry.flight = None;
    }
}

type Pending<J> = Rc<RefCell<Option<Waiter<J>>>>;

fn attach_abort<J: Js>(catalog: &Catalog<J>, waiter: &Pending<J>, signal: J::Value) -> JsResult<J, ()> {
    let js = catalog.js;
    if js.is_undefined(&signal) {
        return Ok(());
    }
    let pending = Rc::clone(waiter);
    let constructor = js.get(&catalog.hooks, "AgentSdkError")?;
    let abort = js.function(move |_| {
        let error = js.construct(
            &constructor,
            &[
                js.string("Model catalog request was cancelled"),
                js.string("RUNTIME_OPERATION_ABORTED"),
            ],
        );
        finish(
            js,
            &pending,
            Err(error.map_or_else(|error| error, |value| js.throw(value))),
        );
        Ok(js.undefined())
    })?;
    let release = js.call(&catalog.resources, "onAbort", &[signal, abort])?;
    if let Some(waiter) = waiter.borrow_mut().as_mut() {
        waiter.release = release;
    }
    Ok(())
}

fn reaction<J: Js>(js: J, pending: Pending<J>, rejected: bool) -> JsResult<J> {
    js.function(move |[value, _, _]| {
        finish(js, &pending, if rejected { Err(js.throw(value)) } else { Ok(value) });
        Ok(js.undefined())
    })
}

struct Waiter<J: Js> {
    flight: Rc<Flight<J>>,
    resolve: J::Value,
    reject: J::Value,
    release: J::Value,
}

fn finish<J: Js>(js: J, pending: &RefCell<Option<Waiter<J>>>, result: JsResult<J>) {
    let Some(waiter) = pending.take() else { return };
    let flight = waiter.flight;
    let result = (|| {
        if !js.is_undefined(&waiter.release) {
            js.invoke(&waiter.release, &js.undefined(), &[])?;
        }
        let remaining = flight.waiters.get() - 1;
        flight.waiters.set(remaining);
        if remaining == 0 && !flight.settled.get() {
            js.call(&flight.controller, "abort", &[])?;
        }
        result
    })();
    settle(js, &waiter.resolve, &waiter.reject, result);
}
