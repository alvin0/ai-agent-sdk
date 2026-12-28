use super::{Call, Source};
use crate::js_glue::{
    Js, JsResult,
    promise::{Completion, Scope, start},
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

#[derive(Clone, Copy)]
enum Action {
    Next,
    Return,
    Throw,
}

struct Request<J: Js> {
    action: Action,
    value: J::Value,
    result: Completion<J::Value>,
}

struct Iterator<J: Js> {
    js: J,
    call: RefCell<Option<Rc<Call<J>>>>,
    started: Cell<bool>,
    unavailable: Cell<bool>,
    busy: Cell<bool>,
    queued: RefCell<VecDeque<Request<J>>>,
    source: RefCell<Option<Source<J>>>,
    exhausted: Cell<bool>,
}

pub(super) fn create<J: Js>(call: Rc<Call<J>>) -> JsResult<J> {
    let js = call.js;
    let prototype = js.get_static(&call.hooks, "asyncGeneratorPrototype")?;
    let active = js.get_static(&call.hooks, "activeIterators")?;
    let iterator = build(js, Some(Rc::clone(&call)), prototype, false)?;
    call.hook("registerModelRead", &[iterator.clone(), call.hooks.clone()])?;
    let weak = Rc::downgrade(&call);
    let snapshot = js.function(move |_| {
        weak.upgrade()
            .map_or_else(|| Ok(js.undefined()), |call| call.unsettled_report())
    })?;
    js.call_static(&active, "set", &[iterator.clone(), snapshot])?;
    Ok(iterator)
}

pub(super) fn unavailable<J: Js>(js: J, prototype: J::Value) -> JsResult<J> {
    build(js, None, prototype, true)
}

fn build<J: Js>(js: J, call: Option<Rc<Call<J>>>, prototype: J::Value, unavailable: bool) -> JsResult<J> {
    let iterator = js.call_static(&js.global_value("Object")?, "create", &[prototype])?;
    let state = Rc::new(Iterator {
        js,
        call: RefCell::new(call),
        started: Cell::default(),
        unavailable: Cell::new(unavailable),
        busy: Cell::default(),
        queued: RefCell::default(),
        source: RefCell::default(),
        exhausted: Cell::default(),
    });
    for (name, action) in [
        ("next", Action::Next),
        ("return", Action::Return),
        ("throw", Action::Throw),
    ] {
        let state = Rc::clone(&state);
        js.set(
            &iterator,
            name,
            &js.function(move |[value, _, _]| state.request(action, value))?,
        )?;
    }
    Ok(iterator)
}

impl<J: Js> Iterator<J> {
    fn request(self: &Rc<Self>, action: Action, value: J::Value) -> JsResult<J> {
        let (promise, result) = Completion::open(self.js)?;
        self.queued.borrow_mut().push_back(Request { action, value, result });
        if !self.busy.replace(true) {
            self.drain();
        }
        Ok(promise)
    }

    fn drain(self: &Rc<Self>) {
        let js = self.js;
        let running = Rc::clone(self);
        start(js, |scope| async move { running.run_queue(&scope).await }, |_| {});
    }

    async fn run_queue(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        loop {
            let request = self.queued.borrow_mut().pop_front();
            let Some(Request { action, value, result }) = request else {
                break;
            };
            let outcome = self.step(scope, action, value).await;
            result.finish(js, outcome);
        }
        if self.call.borrow().is_none() {
            self.queued.borrow_mut().shrink_to_fit();
        }
        self.busy.set(false);
        Ok(js.undefined())
    }

    async fn step(&self, scope: &Scope<J>, action: Action, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let call = self.call.borrow().clone();
        let Some(call) = call else {
            let unavailable = self.unavailable.replace(false);
            if unavailable && matches!(action, Action::Next) {
                return Err(js.error("Error", "a model call handle can only be iterated once"));
            }
            return terminal(js, scope, action, value).await;
        };
        if !self.started.replace(true) {
            if !matches!(action, Action::Next) {
                self.call.take();
                let result = terminal(js, scope, action, value.clone()).await;
                match action {
                    Action::Throw => call.stream_error(value)?,
                    _ => call.status.set("aborted"),
                }
                call.finalize(scope).await?;
                return result;
            }
            // The JS iterator itself is the suspension point of run_call.
            // Its consumer provides demand, so begin and complete can share
            // this Rust frame without an intermediate pipe promise.
            match call.open(scope).await {
                Ok(source) => {
                    self.source.replace(Some(source));
                }
                Err(error) => return self.finish(scope, &call, Err(error)).await,
            }
        }
        let result = match action {
            Action::Next => self.next(scope, &call).await,
            Action::Return => scope.wait_result(Ok(value)).await.map(|value| (value, true)),
            Action::Throw => Err(js.throw(value)),
        };
        match result {
            Ok((chunk, false)) => item(js, chunk, false),
            terminal => self.finish(scope, &call, terminal).await,
        }
    }

    async fn finish(&self, scope: &Scope<J>, call: &Call<J>, terminal: JsResult<J, (J::Value, bool)>) -> JsResult<J> {
        let js = self.js;
        self.call.take();
        let source = self.source.take();
        let (value, error) = match terminal {
            Ok((value, _)) => (value, None),
            Err(error) => {
                let thrown = js.caught(error)?;
                call.stream_error(thrown.clone())?;
                (js.undefined(), Some(thrown))
            }
        };
        if !self.exhausted.get() {
            if error.as_ref().is_none_or(|value| js.is_undefined(value)) {
                call.status.set("aborted");
            }
            if let Some(source) = source {
                Self::close(call, scope, &source).await?;
            }
        }
        call.finalize(scope).await?;
        match error {
            Some(thrown) => Err(js.throw(thrown)),
            None => item(js, value, true),
        }
    }

    async fn close(call: &Call<J>, scope: &Scope<J>, source: &Source<J>) -> JsResult<J, ()> {
        let js = call.js;
        let result = match source {
            Source::Adapter(cursor) => cursor.close(scope).await,
            Source::Iterable(source) => {
                let close = js.get_static(source, "return")?;
                if js.nullish(&close) {
                    return Ok(());
                }
                scope.wait_result(js.invoke(&close, source, &[])).await.map(|_| ())
            }
        };
        let needs_error = call.error.borrow().is_none();
        if let Err(error) = result
            && needs_error
        {
            call.remember_error(call.hook("safeErrorRecord", &[js.caught(error)?])?);
        }
        Ok(())
    }

    async fn next(&self, scope: &Scope<J>, call: &Rc<Call<J>>) -> JsResult<J, (J::Value, bool)> {
        let js = self.js;
        let iterator = self.source.borrow().clone();
        let Some(iterator) = iterator else {
            return Ok((js.undefined(), true));
        };
        let chunk = match iterator {
            Source::Adapter(cursor) => cursor.next(scope).await?,
            Source::Iterable(iterator) => {
                let pending = js.call_static(&iterator, "next", &[])?;
                let item = scope.wait_result(Ok(pending)).await?;
                if js.truthy(&js.get_static(&item, "done")?) {
                    None
                } else {
                    Some(js.get_static(&item, "value")?)
                }
            }
        };
        let Some(chunk) = chunk else {
            self.exhausted.set(true);
            return Ok((js.undefined(), true));
        };
        let opening = call.first_output.get().is_none();
        call.record_chunk(&chunk, &js.get_static(&chunk, "type")?)?;
        if opening
            && call.first_output.get().is_some()
            && let Some(Source::Adapter(cursor)) = self.source.borrow().as_ref()
            && let Some(source) = cursor.iterator.borrow().as_ref()
        {
            let record = record(js, Rc::downgrade(call), Rc::downgrade(cursor))?;
            js.extend(&call.hooks, &[("packetSource", source.clone()), ("record", record)])?;
        }
        let chunk = scope.wait_result(Ok(chunk)).await?;
        Ok((chunk, false))
    }
}

fn record<J: Js>(
    js: J,
    call: std::rc::Weak<Call<J>>,
    cursor: std::rc::Weak<crate::js_glue::model_stream::Cursor<J>>,
) -> JsResult<J> {
    js.function(move |[value, kind, terminal]| {
        let (Some(call), Some(cursor)) = (call.upgrade(), cursor.upgrade()) else {
            return Ok(js.undefined());
        };
        if js.is_undefined(&terminal) {
            call.record_chunk(&value, &kind)?;
            return Ok(value);
        }
        let Some(chunk) = cursor.accept(&terminal)? else {
            return Ok(js.undefined());
        };
        call.record_chunk(&chunk, &js.get_static(&chunk, "type")?)?;
        Ok(chunk)
    })
}

fn item<J: Js>(js: J, value: J::Value, done: bool) -> JsResult<J> {
    js.record_static(&[("value", value), ("done", js.boolean(done))])
}

async fn terminal<J: Js>(js: J, scope: &Scope<J>, action: Action, value: J::Value) -> JsResult<J> {
    match action {
        Action::Next => item(js, js.undefined(), true),
        Action::Return => item(js, scope.wait_result(Ok(value)).await?, true),
        Action::Throw => Err(js.throw(value)),
    }
}
