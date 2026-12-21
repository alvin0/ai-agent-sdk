//! Lazy async delegation with the request ordering of an async generator.
use super::{
    Js, JsResult,
    promise::{Channel, Completion, Scope, start},
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    future::Future,
    pin::Pin,
    rc::Rc,
};

#[derive(Clone, Copy)]
pub(super) enum Action {
    Next,
    Return,
    Throw,
}

pub(super) type FutureResult<'a, J> = Pin<Box<dyn Future<Output = JsResult<J>> + 'a>>;
type Begin<'a, J> = Pin<Box<dyn Future<Output = JsResult<J, Opened<J>>> + 'a>>;
type Open<J> = Box<dyn for<'a> FnOnce(&'a Scope<J>) -> Begin<'a, J>>;
type Queue<J> = VecDeque<(Action, <J as Js>::Value, Completion<<J as Js>::Value>)>;

pub(super) trait Producer<J: Js> {
    fn step<'a>(&'a self, scope: &'a Scope<J>, action: Action, input: J::Value) -> FutureResult<'a, J>;
}

pub(super) enum Opened<J: Js> {
    Iterable(J::Value),
    Producer(Rc<dyn Producer<J>>),
}

#[derive(Clone)]
struct Source<V> {
    iterator: V,
    next: V,
    synchronous: bool,
}

struct Delegate<J: Js> {
    js: J,
    open: Cell<Option<Open<J>>>,
    iterator: RefCell<Option<Source<J::Value>>>,
    producer: RefCell<Option<Rc<dyn Producer<J>>>>,
    queue: RefCell<Queue<J>>,
    running: Cell<bool>,
    channel: Option<Rc<Channel<J>>>,
}

pub(super) fn lazy<J: Js>(
    js: J,
    prototype: J::Value,
    open: impl for<'a> FnOnce(&'a Scope<J>) -> FutureResult<'a, J> + 'static,
) -> JsResult<J> {
    lazy_producer(js, prototype, move |scope| {
        Box::pin(async move { open(scope).await.map(Opened::Iterable) })
    })
}

pub(super) fn lazy_producer<J: Js>(
    js: J,
    prototype: J::Value,
    open: impl for<'a> FnOnce(&'a Scope<J>) -> Begin<'a, J> + 'static,
) -> JsResult<J> {
    producer_with_channel(js, prototype, None, open)
}

pub(super) fn observed_producer<J: Js>(
    js: J,
    hooks: &J::Value,
    open: impl for<'a> FnOnce(&'a Scope<J>) -> Begin<'a, J> + 'static,
) -> JsResult<J> {
    let prototype = js.get_object_static(hooks, "asyncGeneratorPrototype")?;
    let effect = js.get_object_static(hooks, "awaitProviderEffect")?;
    producer_with_channel(js, prototype, Channel::new(js, effect)?, open)
}

fn producer_with_channel<J: Js>(
    js: J,
    prototype: J::Value,
    channel: Option<Rc<Channel<J>>>,
    open: impl for<'a> FnOnce(&'a Scope<J>) -> Begin<'a, J> + 'static,
) -> JsResult<J> {
    let iterator = js.call(&js.global_value("Object")?, "create", &[prototype])?;
    let delegate = Rc::new(Delegate {
        js,
        open: Cell::new(Some(Box::new(open))),
        iterator: RefCell::default(),
        producer: RefCell::default(),
        queue: RefCell::default(),
        running: Cell::default(),
        channel,
    });
    let dispatch = js.function(move |[method, input, _]| {
        let action = if js.equal(&method, &js.boolean(true)) {
            Action::Return
        } else if js.equal(&method, &js.boolean(false)) {
            Action::Throw
        } else {
            Action::Next
        };
        delegate.request(action, input)
    })?;
    for (name, tag) in [
        ("next", js.undefined()),
        ("return", js.boolean(true)),
        ("throw", js.boolean(false)),
    ] {
        let callback = js.call_static(&dispatch, "bind", &[js.undefined(), tag])?;
        js.set_static(&iterator, name, &callback)?;
    }
    Ok(iterator)
}

impl<J: Js> Delegate<J> {
    fn request(self: &Rc<Self>, action: Action, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let (promise, deferred) = Completion::open(js)?;
        self.queue.borrow_mut().push_back((action, input, deferred));
        if !self.running.replace(true) {
            let this = Rc::clone(self);
            start(
                js,
                |mut scope| async move {
                    scope.channel = this.channel.clone();
                    this.drain(&scope).await
                },
                |_| {},
            );
        }
        Ok(promise)
    }

    async fn drain(&self, scope: &Scope<J>) -> JsResult<J> {
        loop {
            let request = self.queue.borrow_mut().pop_front();
            let Some((action, input, deferred)) = request else {
                break;
            };
            let result = self.step(scope, action, input).await;
            if result.is_err() {
                self.iterator.take();
                self.producer.take();
            }
            deferred.finish(self.js, result);
        }
        self.running.set(false);
        Ok(self.js.undefined())
    }

    async fn step(&self, scope: &Scope<J>, action: Action, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let first = self.open_first(scope, action).await?;
        let producer = self.producer.borrow().clone();
        if let Some(producer) = producer {
            let result = producer.step(scope, action, input).await?;
            if js.truthy(&js.get_static(&result, "done")?) {
                self.producer.take();
            }
            return Ok(result);
        }
        let current = self.iterator.borrow().clone();
        let Some(Source {
            iterator,
            next,
            synchronous,
        }) = current
        else {
            let value = match action {
                Action::Next => js.undefined(),
                Action::Return => scope.wait_result(Ok(input)).await?,
                Action::Throw => return Err(js.throw(input)),
            };
            return item(js, value, true);
        };
        let method = match action {
            Action::Next => next,
            Action::Return => js.get(&iterator, "return")?,
            Action::Throw => js.get(&iterator, "throw")?,
        };
        if js.nullish(&method) {
            return self.missing(scope, &iterator, (action, input)).await;
        }
        let value = if first { js.undefined() } else { input };
        let result = js.invoke(&method, &iterator, &[value])?;
        let result = if synchronous {
            result
        } else {
            scope.wait_result(Ok(result)).await?
        };
        self.check_object(&result)?;
        let done = js.truthy(&js.get(&result, "done")?);
        let value = js.get(&result, "value")?;
        let value = if synchronous {
            scope.wait_result(Ok(value)).await?
        } else {
            value
        };
        if done {
            self.iterator.take();
        }
        item(js, value, done)
    }

    async fn open_first(&self, scope: &Scope<J>, action: Action) -> JsResult<J, bool> {
        let Some(open) = self.open.take() else {
            return Ok(false);
        };
        if !matches!(action, Action::Next) {
            return Ok(false);
        }
        match open(scope).await? {
            Opened::Iterable(source) => {
                self.iterator.replace(Some(self.source(source)?));
            }
            Opened::Producer(producer) => {
                self.producer.replace(Some(producer));
            }
        }
        Ok(true)
    }

    fn source(&self, source: J::Value) -> JsResult<J, Source<J::Value>> {
        let js = self.js;
        if js.nullish(&source) {
            return Err(js.error("TypeError", "Value is not async iterable"));
        }
        let symbol = js.global_value("Symbol")?;
        let reflect = js.global_value("Reflect")?;
        let object = js.global_call("Object", std::slice::from_ref(&source))?;
        let method = js.call(&reflect, "get", &[object.clone(), js.get(&symbol, "asyncIterator")?])?;
        let synchronous = js.nullish(&method);
        let method = if synchronous {
            js.call(&reflect, "get", &[object, js.get(&symbol, "iterator")?])?
        } else {
            method
        };
        let iterator = js.invoke(&method, &source, &[])?;
        self.check_object(&iterator)?;
        let next = js.get(&iterator, "next")?;
        Ok(Source {
            iterator,
            next,
            synchronous,
        })
    }

    async fn missing(&self, scope: &Scope<J>, iterator: &J::Value, request: (Action, J::Value)) -> JsResult<J> {
        let (action, input) = request;
        let js = self.js;
        self.iterator.take();
        match action {
            Action::Return => item(js, scope.wait_result(Ok(input)).await?, true),
            Action::Throw => {
                let close = js.get(iterator, "return")?;
                if !js.nullish(&close) {
                    let result = scope.wait_result(Ok(js.invoke(&close, iterator, &[])?)).await?;
                    self.check_object(&result)?;
                }
                Err(js.error("TypeError", "The iterator does not provide a 'throw' method"))
            }
            Action::Next => Err(js.error("TypeError", "The iterator does not provide a 'next' method")),
        }
    }

    fn check_object(&self, result: &J::Value) -> JsResult<J, ()> {
        match self.js.type_of(result) {
            super::Type::Object | super::Type::Function => Ok(()),
            _ => Err(self.js.error("TypeError", "Iterator result is not an object")),
        }
    }
}

fn item<J: Js>(js: J, value: J::Value, done: bool) -> JsResult<J> {
    js.record(&[("value", value), ("done", js.boolean(done))])
}
