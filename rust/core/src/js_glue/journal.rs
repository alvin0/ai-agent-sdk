mod batch;
mod capture;
mod delivery;
mod disk;
mod retention;

use super::{
    Js, JsResult, Type,
    promise::{Deferred, Scope, promise},
    run_task,
};
use crate::observability::companion::advanced_journal::EventIndex;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    future::Future,
    rc::Rc,
};

type Handle<J> = <J as Js>::Value;

pub fn journal_bridge<J: Js>(js: J, method: &str, args: J::Value, hooks: J::Value) -> JsResult<J> {
    match method {
        "advancedJournal" => {
            let runtime = js.get(&args, "2")?;
            for name in ["callHost", "policy"] {
                js.set(&hooks, name, &js.get(&runtime, name)?)?;
            }
            let pid = js.get(&js.global_value("process")?, "pid")?;
            js.set(&hooks, "processId", &js.call(&pid, "toString", &[])?)?;
            Journal::open(js, js.get(&args, "0")?, hooks, js.get(&args, "1")?)
        }
        _ => Err(js.error("TypeError", "Unknown SDK JavaScript operation")),
    }
}

struct Segment<J: Js> {
    name: String,
    day: String,
    handle: J::Value,
    bytes: f64,
}

struct Stage<J: Js> {
    token: Rc<()>,
    json: String,
    promise: J::Value,
}

struct Receipt<J: Js> {
    ids: Vec<String>,
    hash: String,
    promise: J::Value,
    delivered: Cell<bool>,
}

struct Journal<J: Js> {
    js: J,
    hooks: J::Value,
    options: J::Value,
    mode: J::Value,
    root: RefCell<Option<J::Value>>,
    tail: RefCell<J::Value>,
    current: RefCell<Option<Segment<J>>>,
    pending: RefCell<HashMap<String, Stage<J>>>,
    batches: RefCell<HashMap<String, Rc<Receipt<J>>>>,
    retained: RefCell<EventIndex>,
    timer: RefCell<Option<J::Value>>,
    unsynced: Cell<u64>,
    critical: Cell<u32>,
    closing: Cell<bool>,
    shutdown: RefCell<Option<J::Value>>,
    failed: RefCell<Option<J::Value>>,
}

impl<J: Js> Journal<J> {
    fn open(js: J, input: J::Value, hooks: J::Value, owner: J::Value) -> JsResult<J> {
        if js.type_of(&input) != Type::Object {
            return Err(js.error("TypeError", "journal options are required"));
        }
        let mode = js.get(&input, "mode")?;
        let bounds = js.call(&hooks, "policy", &[js.string("journal.boundary"), mode])?;
        let id = js.get(&input, "id")?;
        let id = if js.nullish(&id) { js.string("journal") } else { id };
        js.call(&hooks, "policy", &[js.string("journal.id"), id.clone()])?;
        let bounds = js.call(&js.global_value("Object")?, "freeze", &[bounds])?;
        let mode = js.get(&input, "mode")?;
        let options = js.record(&[("mode", mode.clone())])?;
        js.spread(&options, js.call(&hooks, "limits", std::slice::from_ref(&input))?)?;
        let root_input = js.get(&input, "rootDir")?;
        let state = Rc::new(Self {
            js,
            hooks,
            options,
            mode,
            root: RefCell::default(),
            tail: RefCell::new(Self::resolve(js, &js.undefined())?),
            current: RefCell::default(),
            pending: RefCell::default(),
            retained: RefCell::default(),
            batches: RefCell::default(),
            timer: RefCell::default(),
            unsynced: Cell::default(),
            critical: Cell::default(),
            closing: Cell::default(),
            shutdown: RefCell::default(),
            failed: RefCell::default(),
        });
        let root = promise(js, |scope| Rc::clone(&state).initialize(scope, root_input))?;
        state.ignore_rejection(&root)?;
        state.root.replace(Some(root));
        js.set(&owner, "id", &id)?;
        js.set(&owner, "supportedBoundaries", &bounds)?;
        let api = js.record(&[("id", id), ("supportedBoundaries", bounds)])?;
        state.install_methods(&api)?;
        let get = js.function(move |_| state.current_value())?;
        let descriptor = js.record(&[
            ("get", get),
            ("enumerable", js.boolean(true)),
            ("configurable", js.boolean(true)),
        ])?;
        js.call(
            &js.global_value("Object")?,
            "defineProperty",
            &[owner, js.string("current"), descriptor],
        )?;
        Ok(api)
    }

    fn install_methods(self: &Rc<Self>, api: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        for method in [
            "ready",
            "stage",
            "export",
            "acknowledgeBatch",
            "acknowledgeEvents",
            "recover",
            "cleanup",
            "stats",
            "shutdown",
        ] {
            let state = Rc::clone(self);
            let run = js.function(move |[first, second, _]| state.dispatch(method, first, second))?;
            js.set(api, method, &run)?;
        }
        Ok(())
    }

    fn dispatch(self: &Rc<Self>, method: &'static str, first: J::Value, second: J::Value) -> JsResult<J> {
        let js = self.js;
        match method {
            "ready" => promise(js, |scope| Rc::clone(self).ready(scope)),
            "stage" => self.stage(first),
            "export" => promise(js, |scope| Rc::clone(self).export(scope, first, second)),
            "acknowledgeBatch" => promise(js, |scope| Rc::clone(self).acknowledge_batch(scope, first)),
            "acknowledgeEvents" => promise(js, |scope| Rc::clone(self).acknowledge_events(scope, first)),
            "recover" | "cleanup" | "stats" => self.maintenance(method),
            "shutdown" => self.shutdown(),
            _ => Err(js.error("TypeError", "Unknown journal operation")),
        }
    }

    fn current_value(&self) -> JsResult<J> {
        let js = self.js;
        let current = self.current.borrow().as_ref().map(|segment| {
            (
                segment.name.clone(),
                segment.day.clone(),
                segment.handle.clone(),
                segment.bytes,
            )
        });
        let Some((name, day, handle, bytes)) = current else {
            return Ok(js.undefined());
        };
        js.record(&[
            ("name", js.string(&name)),
            ("day", js.string(&day)),
            ("handle", handle),
            ("bytes", js.number(bytes)),
        ])
    }

    fn root(&self) -> JsResult<J> {
        self.root
            .borrow()
            .clone()
            .ok_or_else(|| self.failure("io", "journal initialization did not start", None))
    }

    async fn ready(self: Rc<Self>, scope: Scope<J>) -> JsResult<J> {
        scope.wait_result(self.root()).await?;
        Ok(self.js.undefined())
    }

    fn failure(&self, code: &str, message: &str, cause: Option<J::Value>) -> J::Error {
        let js = self.js;
        match js.call(
            &self.hooks,
            "failure",
            &[
                js.string(code),
                js.string(message),
                cause.unwrap_or_else(|| js.undefined()),
            ],
        ) {
            Ok(value) => js.throw(value),
            Err(error) => error,
        }
    }

    fn check_failed(&self) -> JsResult<J, ()> {
        match self.failed.borrow().clone() {
            Some(error) => Err(self.js.throw(error)),
            None => Ok(()),
        }
    }

    fn check_closed(&self) -> JsResult<J, ()> {
        if self.closing.get() {
            return Err(self.failure("io", "observation journal is closed", None));
        }
        Ok(())
    }

    fn resolve(js: J, value: &J::Value) -> JsResult<J> {
        js.call(&js.global_value("Promise")?, "resolve", std::slice::from_ref(value))
    }

    fn ignore_rejection(&self, value: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(value, "catch", &[js.function(move |_| Ok(js.undefined()))?])
    }

    fn enqueue<F, Fut>(self: &Rc<Self>, operation: F) -> JsResult<J>
    where
        F: Fn(Scope<J>, Rc<Self>) -> Fut + 'static,
        Fut: Future<Output = JsResult<J>> + 'static,
    {
        let js = self.js;
        let tail = self.tail.borrow().clone();
        let state = Rc::clone(self);
        let next = js.function(move |_| promise(js, |scope| operation(scope, Rc::clone(&state))))?;
        let result = js.call(&tail, "then", &[next])?;
        self.tail.replace(self.ignore_rejection(&result)?);
        Ok(result)
    }

    fn policy(&self, operation: &str, value: J::Value) -> JsResult<J> {
        self.hook("policy", &[self.js.string(operation), value])
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, name, args)
    }

    /// UTF-8 bytes of `text` as a Node `Buffer`.
    fn bytes(&self, text: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(&js.global_value("Buffer")?, "from", &[text])
    }

    fn text(&self, value: &J::Value, key: &str) -> JsResult<J, String> {
        let js = self.js;
        js.text(&js.get(value, key)?)
            .ok_or_else(|| js.error("TypeError", &format!("Expected string journal field {key}")))
    }

    fn number(&self, value: &J::Value, key: &str) -> JsResult<J, f64> {
        let js = self.js;
        Ok(js.numeric(&js.get(value, key)?).unwrap_or(f64::NAN))
    }

    fn uses_mode(&self, mode: &str) -> bool {
        self.js.equal(&self.mode, &self.js.string(mode))
    }

    fn option(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.options, key)
    }

    fn freeze(&self, value: J::Value) -> JsResult<J> {
        self.hook("freeze", &[value])
    }

    async fn effect(&self, scope: &Scope<J>, name: &str, args: Vec<J::Value>) -> JsResult<J> {
        self.effect_on(scope, (&self.hooks, name), args).await
    }

    async fn effect_on(
        &self,
        scope: &Scope<J>,
        (receiver, name): (&J::Value, &str),
        args: Vec<J::Value>,
    ) -> JsResult<J> {
        let js = self.js;
        let task = self.hook("callHost", &[js.string(name), js.string("null")])?;
        let output = Rc::new(RefCell::new(None));
        let captured = Rc::clone(&output);
        let receiver = receiver.clone();
        let name = name.to_owned();
        let call = js.function(move |_| {
            let invocation = js.call(&receiver, &name, &args);
            let captured = Rc::clone(&captured);
            let invocation = invocation?;
            promise(js, |scope| async move {
                captured.replace(Some(scope.wait_result(Ok(invocation)).await?));
                Ok(js.null())
            })
        })?;
        let host = js.record(&[("call", call)])?;
        let options = js.record(&[("opaqueErrors", js.boolean(true))])?;
        let args = js.array(&[task, host, options])?;
        scope.wait_result(run_task(js, args)).await?;
        let value = output.take();
        value.ok_or_else(|| js.error("Error", "Journal effect returned no result"))
    }
}

fn settle_value<J: Js>(js: J, callback: &Handle<J>, value: J::Value) -> JsResult<J> {
    js.invoke(callback, &js.undefined(), &[value])
}
