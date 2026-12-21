use crate::js_glue::{
    Js, JsResult,
    callback::callback_with,
    delegate,
    promise::{Deferred, Scope, promise},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(in crate::js_glue::provider) fn race<J: Js>(js: J, value: J::Value, signal: J::Value) -> JsResult<J> {
    if js.truthy(&js.get(&signal, "aborted")?) {
        js.call(&value, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        return Err(js.throw(reason(js, &signal)?));
    }
    let deferred = Deferred::new(js)?;
    let listener = Rc::new(RefCell::new(None));
    let listener_ref = Rc::downgrade(&listener);
    let target = signal.clone();
    let reject = deferred.reject.clone();
    let abort = js.function(move |_| {
        if let Some(listener) = listener_ref.upgrade() {
            remove(js, &target, &listener)?;
            js.invoke(&reject, &js.undefined(), &[reason(js, &target)?])?;
        }
        Ok(js.undefined())
    })?;
    listener.replace(Some(abort.clone()));
    js.listen(&signal, &abort)?;
    let complete = reaction(js, &signal, &listener, deferred.resolve)?;
    let fail = reaction(js, &signal, &listener, deferred.reject)?;
    if let Err(error) = js.call(&value, "then", &[complete, fail]) {
        remove(js, &signal, &listener)?;
        return Err(error);
    }
    Ok(deferred.promise)
}

fn reaction<J: Js>(
    js: J,
    signal: &J::Value,
    listener: &Rc<RefCell<Option<J::Value>>>,
    settle: J::Value,
) -> JsResult<J> {
    let signal = signal.clone();
    let listener = Rc::clone(listener);
    js.function(move |[value, _, _]| {
        remove(js, &signal, &listener)?;
        js.invoke(&settle, &js.undefined(), &[value])
    })
}

fn remove<J: Js>(js: J, signal: &J::Value, listener: &RefCell<Option<J::Value>>) -> JsResult<J, ()> {
    let listener = listener.take();
    if let Some(listener) = listener {
        js.unlisten(signal, &listener)?;
    }
    Ok(())
}

pub(in crate::js_glue::provider) fn reason<J: Js>(js: J, signal: &J::Value) -> JsResult<J> {
    let reason = js.get(signal, "reason")?;
    if js.nullish(&reason) {
        js.new_instance("Error", &[js.string("operation aborted")])
    } else {
        Ok(reason)
    }
}

pub(super) fn stream<J: Js>(js: J, source: J::Value, signal: J::Value, hooks: J::Value) -> JsResult<J> {
    let prototype = js.get(&js.get(&hooks, "asyncGenerator")?, "prototype")?;
    let prototype = js.call(&js.global_value("Object")?, "getPrototypeOf", &[prototype])?;
    delegate::lazy(js, prototype, move |_| {
        Box::pin(async move { open(js, source, signal) })
    })
}

fn open<J: Js>(js: J, source: J::Value, signal: J::Value) -> JsResult<J> {
    let symbol = js.iterator_key(true)?;
    let reflect = js.global_value("Reflect")?;
    let method = js.call(&reflect, "get", &[source.clone(), symbol.clone()])?;
    let iterator = js.invoke(&method, &source, &[])?;
    let race = StreamRace::new(js, signal)?;
    let guard = Rc::new(Guard {
        js,
        iterator,
        race,
        closed: Cell::new(false),
    });
    let calling = Rc::clone(&guard);
    let next = js.function(move |_| {
        let guard = Rc::clone(&calling);
        promise(js, move |scope| async move { guard.next(&scope).await })
    })?;
    let stopping = Rc::clone(&guard);
    let done = js.function(move |[value, _, _]| {
        let guard = Rc::clone(&stopping);
        promise(js, move |scope| async move {
            let result = scope.wait_result(Ok(value)).await;
            guard.close(&scope, false).await?;
            frame(js, true, result?)
        })
    })?;
    let throw = js.function(move |[error, _, _]| {
        let guard = Rc::clone(&guard);
        promise(js, move |scope| async move {
            guard.close(&scope, false).await?;
            Err(js.throw(error))
        })
    })?;
    let wrapper = js.record(&[("next", next), ("return", done), ("throw", throw)])?;
    let iterate = callback_with(js, &wrapper, |_, wrapper, _| Ok(wrapper))?;
    js.call(&reflect, "set", &[wrapper.clone(), symbol, iterate])?;
    Ok(wrapper)
}

struct Guard<J: Js> {
    js: J,
    iterator: J::Value,
    race: Rc<StreamRace<J>>,
    closed: Cell<bool>,
}

impl<J: Js> Guard<J> {
    async fn next(&self, scope: &Scope<J>) -> JsResult<J> {
        let result = self.advance(scope).await;
        if result.is_err() {
            self.close(scope, false).await?;
        }
        result
    }

    async fn advance(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let pending = js.call(&self.iterator, "next", &[])?;
        let item = scope.wait_result(self.race.next(pending)).await?;
        if js.equal(&js.get(&item, "done")?, &js.boolean(true)) {
            self.close(scope, true).await?;
            return frame(js, true, js.undefined());
        }
        let value = scope.wait_result(Ok(js.get(&item, "value")?)).await?;
        frame(js, false, value)
    }

    async fn close(&self, scope: &Scope<J>, exhausted: bool) -> JsResult<J, ()> {
        if self.closed.replace(true) {
            return Ok(());
        }
        let js = self.js;
        self.race.dispose()?;
        if exhausted {
            return Ok(());
        }
        let close = js.get(&self.iterator, "return")?;
        if js.nullish(&close) {
            return Ok(());
        }
        let iterator = self.iterator.clone();
        let close = js.function(move |_| js.invoke(&close, &iterator, &[]))?;
        let then = js.call(
            &js.call(&js.global_value("Promise")?, "resolve", &[])?,
            "then",
            &[close],
        )?;
        super::settle_bounded(js, scope, then).await?;
        Ok(())
    }
}

struct StreamRace<J: Js> {
    js: J,
    signal: J::Value,
    aborted: Cell<bool>,
    listener: RefCell<Option<J::Value>>,
    reject: RefCell<Option<J::Value>>,
}

impl<J: Js> StreamRace<J> {
    fn new(js: J, signal: J::Value) -> JsResult<J, Rc<Self>> {
        let aborted = js.truthy(&js.get(&signal, "aborted")?);
        let race = Rc::new(Self {
            js,
            signal,
            aborted: Cell::new(aborted),
            listener: RefCell::default(),
            reject: RefCell::default(),
        });
        if !aborted {
            let listener = race.listener()?;
            js.listen(&race.signal, &listener)?;
            race.listener.replace(Some(listener));
        }
        Ok(race)
    }

    fn listener(self: &Rc<Self>) -> JsResult<J> {
        let js = self.js;
        let weak = Rc::downgrade(self);
        js.function(move |_| {
            if let Some(race) = weak.upgrade() {
                race.abort()?;
            }
            Ok(js.undefined())
        })
    }

    fn abort(&self) -> JsResult<J, ()> {
        self.aborted.set(true);
        if let Some(reject) = self.reject.take() {
            let js = self.js;
            js.invoke(&reject, &js.undefined(), &[reason(js, &self.signal)?])?;
        }
        Ok(())
    }

    fn next(self: &Rc<Self>, pending: J::Value) -> JsResult<J> {
        let js = self.js;
        if self.aborted.get() {
            js.call(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
            return Err(js.throw(reason(js, &self.signal)?));
        }
        let deferred = Deferred::new(js)?;
        self.reject.replace(Some(deferred.reject.clone()));
        let fulfill = self.reaction(deferred.resolve)?;
        let reject = self.reaction(deferred.reject)?;
        js.call(&pending, "then", &[fulfill, reject])?;
        Ok(deferred.promise)
    }

    fn reaction(self: &Rc<Self>, settle: J::Value) -> JsResult<J> {
        let js = self.js;
        let weak = Rc::downgrade(self);
        js.function(move |[value, _, _]| {
            if let Some(race) = weak.upgrade() {
                race.reject.take();
            }
            js.invoke(&settle, &js.undefined(), &[value])
        })
    }

    fn dispose(&self) -> JsResult<J, ()> {
        self.reject.take();
        remove(self.js, &self.signal, &self.listener)
    }
}

fn frame<J: Js>(js: J, done: bool, value: J::Value) -> JsResult<J> {
    js.record(&[("done", js.boolean(done)), ("value", value)])
}
