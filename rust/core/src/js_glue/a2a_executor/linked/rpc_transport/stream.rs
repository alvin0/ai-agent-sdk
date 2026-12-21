use super::{Js, JsResult, Request, SSE, Scope, effect, invoke};
use crate::{
    a2a::Sse,
    js_glue::{
        Type,
        promise::{Deferred, settle, start},
    },
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

const METHOD: &str = "SendStreamingMessage";

pub(super) fn open<J: Js>(js: J, data: J::Value, input: J::Value, options: J::Value) -> JsResult<J> {
    let request = Request::new(js, data, options)?;
    let generator = invoke(js, &request.hooks, "asyncGenerator", &[])?;
    let object = js.global_value("Object")?;
    let prototype = js.call(&object, "getPrototypeOf", &[generator])?;
    let output = js.call(&object, "create", &[prototype])?;
    let stream = Rc::new(Stream {
        js,
        state: RefCell::new(Some(State::Idle(request, input))),
        queue: RefCell::new(VecDeque::new()),
        active: Cell::new(false),
    });
    for (name, kind) in [("next", Kind::Next), ("return", Kind::Return), ("throw", Kind::Throw)] {
        let stream = Rc::clone(&stream);
        let method = js.function(move |[value, _, _]| stream.schedule(kind, value))?;
        js.set(&output, name, &method)?;
    }
    Ok(output)
}

struct Stream<J: Js> {
    js: J,
    state: RefCell<Option<State<J>>>,
    queue: RefCell<VecDeque<Demand<J>>>,
    active: Cell<bool>,
}

enum State<J: Js> {
    Idle(Request<J>, J::Value),
    Open(Reader<J>),
}

struct Reader<J: Js> {
    reader: J::Value,
    request: Request<J>,
    signal: J::Value,
    id: J::Value,
    parser: Sse,
    rows: VecDeque<String>,
    failure: Option<String>,
    eof: bool,
}

struct Demand<J: Js> {
    kind: Kind,
    value: J::Value,
    deferred: Deferred<J>,
}

#[derive(Clone, Copy)]
enum Kind {
    Next,
    Return,
    Throw,
}

impl<J: Js> Stream<J> {
    fn schedule(self: &Rc<Self>, kind: Kind, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let deferred = Deferred::new(js)?;
        let pending = deferred.promise.clone();
        self.queue.borrow_mut().push_back(Demand { kind, value, deferred });
        if !self.active.replace(true) {
            let stream = Rc::clone(self);
            start(js, |scope| async move { stream.drain(&scope).await }, |_| {});
        }
        Ok(pending)
    }

    async fn drain(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        loop {
            let next = self.queue.borrow_mut().pop_front();
            let Some(Demand { kind, value, deferred }) = next else {
                break;
            };
            let result = self.advance(scope, kind, value).await;
            settle(js, &deferred.resolve, &deferred.reject, result);
        }
        self.active.set(false);
        Ok(js.undefined())
    }

    async fn advance(&self, scope: &Scope<J>, kind: Kind, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = self.state.take();
        match kind {
            Kind::Next => {
                let mut reader = match state {
                    Some(State::Idle(request, input)) => Reader::start(scope, request, input).await?,
                    Some(State::Open(reader)) => reader,
                    None => return frame(js, true, js.undefined()),
                };
                match reader.read(scope).await {
                    Ok(Some(row)) => {
                        self.state.replace(Some(State::Open(reader)));
                        frame(js, false, row)
                    }
                    result => {
                        reader.close(scope).await?;
                        result?;
                        frame(js, true, js.undefined())
                    }
                }
            }
            Kind::Return => {
                let returned = scope.wait_result(Ok(value)).await;
                if let Some(State::Open(reader)) = state {
                    reader.close(scope).await?;
                }
                frame(js, true, returned?)
            }
            Kind::Throw => {
                if let Some(State::Open(reader)) = state {
                    reader.close(scope).await?;
                }
                Err(js.throw(value))
            }
        }
    }
}

impl<J: Js> Reader<J> {
    async fn start(scope: &Scope<J>, request: Request<J>, input: J::Value) -> JsResult<J, Self> {
        let js = request.js;
        let id = request.id()?;
        let response = request.fetch(scope, (input, &id), (METHOD, SSE)).await?;
        request.establish(scope, &response).await?;
        let signal = request.signal()?;
        let body = js.get(&response, "body")?;
        if js.type_of(&body) == Type::Null {
            return Err(js.error("Error", "SSE response body is undefined. Cannot read stream."));
        }
        let decoded = js.call(
            &js.get(&response, "body")?,
            "pipeThrough",
            &[js.new_instance("TextDecoderStream", &[])?],
        )?;
        let reader = js.call(&decoded, "getReader", &[])?;
        Ok(Self {
            reader,
            request,
            signal,
            id,
            parser: Sse::default(),
            rows: VecDeque::new(),
            failure: None,
            eof: false,
        })
    }

    async fn read(&mut self, scope: &Scope<J>) -> JsResult<J, Option<J::Value>> {
        let js = self.request.js;
        loop {
            if let Some(row) = self.rows.pop_front() {
                let value = self.request.result(js.string(&row), self.id.clone(), (METHOD, true))?;
                let codec = js.get(&self.request.hooks, "StreamResponse")?;
                return js.call(&codec, "fromJSON", &[value]).map(Some);
            }
            if let Some(message) = self.failure.take() {
                return Err(js.error("Error", &message));
            }
            if self.eof {
                return Ok(None);
            }
            let chunk = effect(js, scope, ("readSse", self.signal.clone()), || {
                js.call(&self.reader, "read", &[])
            })
            .await?;
            let value = js.text(&js.get(&chunk, "value")?).unwrap_or_default();
            self.eof = js.truthy(&js.get(&chunk, "done")?);
            let (rows, failure) = self.parser.push_batch(&value, self.eof);
            self.rows = rows.into();
            self.failure = failure;
        }
    }

    async fn close(self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.request.js;
        if let Err(error) = scope.wait_result(js.call(&self.reader, "cancel", &[])).await {
            js.caught(error)?;
        }
        js.call(&self.reader, "releaseLock", &[])?;
        Ok(())
    }
}

fn frame<J: Js>(js: J, done: bool, value: J::Value) -> JsResult<J> {
    js.record(&[("value", value), ("done", js.boolean(done))])
}
