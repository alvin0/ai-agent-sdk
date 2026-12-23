pub(super) mod attempts;
pub(super) mod config;
pub(super) mod counters;
mod iterator;
mod report;
pub(super) mod support;

use super::{Js, JsResult, promise::Completion};
use crate::runtime::policy::call_output;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone)]
enum Source<J: Js> {
    Adapter(Rc<super::model_stream::Cursor<J>>),
    Iterable(J::Value),
}

struct Call<J: Js> {
    js: J,
    host: J::Value,
    hooks: J::Value,
    report: Cell<Option<Completion<J::Value>>>,
    dispatched: Rc<Cell<bool>>,
    finished: Cell<bool>,
    status: Cell<&'static str>,
    reason: RefCell<Option<J::Value>>,
    error: RefCell<Option<J::Value>>,
    usage: RefCell<Option<J::Value>>,
    first_output: Cell<Option<f64>>,
}

pub(super) fn handle<J: Js>(js: J, host: J::Value, hooks: J::Value) -> JsResult<J> {
    let (report, completion) = Completion::open(js)?;
    let call = Rc::new(Call {
        js,
        host,
        hooks,
        report: Cell::new(Some(completion)),
        dispatched: Rc::default(),
        finished: Cell::default(),
        status: Cell::new("unknown"),
        reason: RefCell::default(),
        error: RefCell::default(),
        usage: RefCell::default(),
        first_output: Cell::default(),
    });
    let handle = js.record_static(&[
        ("runId", call.get("runId")?),
        ("modelCallId", call.get("modelCallId")?),
        ("report", report),
    ])?;
    let prototype = js.get_static(&call.hooks, "asyncGeneratorPrototype")?;
    let available = Cell::new(Some(call));
    let open = js.function(move |_| match available.take() {
        Some(call) => iterator::create(call),
        None => iterator::unavailable(js, prototype.clone()),
    })?;
    let property = js.record_static(&[("value", open), ("enumerable", js.boolean(true))])?;
    js.call_static(
        &js.global_value("Object")?,
        "defineProperty",
        &[handle.clone(), async_iterator(js)?, property],
    )?;
    freeze(js, handle)
}

pub(super) fn snapshot<J: Js>(js: J, map: J::Value, iterator: J::Value) -> JsResult<J> {
    let read = js.call_static(&map, "get", &[iterator])?;
    if js.is_undefined(&read) {
        return Ok(read);
    }
    js.invoke(&read, &js.undefined(), &[])
}

fn async_iterator<J: Js>(js: J) -> JsResult<J> {
    js.iterator_key(true)
}

fn timestamp<J: Js>(js: J) -> JsResult<J> {
    js.call_static(&js.new_instance("Date", &[])?, "toISOString", &[])
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call_static(&js.global_value("Object")?, "freeze", &[value])
}

impl<J: Js> Call<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.host, key)
    }

    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        continue_call(self.js, &self.hooks, key, args)
    }

    fn number(&self, value: &J::Value) -> f64 {
        self.js.numeric(value).unwrap_or(f64::NAN)
    }

    fn now(&self) -> JsResult<J, f64> {
        Ok(self.number(&self.hook("nowMonotonic", &[])?))
    }

    fn timestamp(&self) -> JsResult<J> {
        timestamp(self.js)
    }

    fn is(&self, value: &J::Value, text: &str) -> bool {
        self.js.equal(value, &self.js.string(text))
    }

    fn set_error(&self, error: J::Value) {
        self.error.replace((!self.js.is_undefined(&error)).then_some(error));
    }

    fn remember_error(&self, error: J::Value) {
        if self.error.borrow().is_none() {
            self.set_error(error);
        }
    }

    fn error_record(&self, kind: &str, message: J::Value, code: &str) -> JsResult<J> {
        let js = self.js;
        freeze(
            js,
            js.record_static(&[
                ("type", js.string(kind)),
                ("message", message),
                ("code", js.string(code)),
            ])?,
        )
    }

    fn record_chunk(&self, chunk: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let accounting = self.get("accounting")?;
        if (self.first_output.get().is_none() || js.truthy(&js.get_static(&accounting, "awaitingFirstOutput")?))
            && js
                .text(&js.get_static(chunk, "type")?)
                .is_some_and(|kind| call_output(&kind))
        {
            let now = self.now()?;
            if self.first_output.get().is_none() {
                self.first_output.set(Some(now));
            }
            js.call_static(&accounting, "markFirstOutput", &[js.number(now)])?;
        }
        if self.is(&js.get_static(chunk, "type")?, "usage") {
            self.usage.replace(Some(js.get_static(chunk, "usage")?));
            js.call_static(&accounting, "recordUsage", &[js.get_static(chunk, "usage")?])?;
        }
        if self.is(&js.get_static(chunk, "type")?, "finish") {
            let reason = js.get_static(&js.get_static(chunk, "reason")?, "kind")?;
            self.reason.replace(Some(reason));
            let status = self.hook("finishStatus", std::slice::from_ref(chunk))?;
            self.status.set(if self.is(&status, "aborted") {
                "aborted"
            } else if self.is(&status, "error") {
                "error"
            } else {
                "success"
            });
            self.set_error(self.hook(
                "safeFailureFromFinish",
                &[chunk.clone(), js.get_static(&self.get("input")?, "isRetryable")?],
            )?);
        }
        Ok(())
    }

    fn stream_error(&self, error: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let signal = js.get_static(&js.get_static(&self.get("input")?, "options")?, "signal")?;
        let aborted = js.equal(&js.opt_get_static(&signal, "aborted")?, &js.boolean(true));
        self.status.set(if aborted { "aborted" } else { "error" });
        self.set_error(self.hook("safeErrorRecord", &[error])?);
        Ok(())
    }

    async fn open(&self, scope: &super::promise::Scope<J>) -> JsResult<J, Source<J>> {
        use super::model_registry::{Registry, Route};
        let js = self.js;
        let input = self.get("input")?;
        let registry = js.get_static(&input, "registry")?;
        let context = self.get("effectiveContext")?;
        let stream = if js.is_undefined(&registry) {
            js.call_static(&input, "stream", &[context])?
        } else {
            let registry = Registry { js, state: registry };
            match registry.raw(&input, context, (Rc::clone(&self.dispatched), self.hooks.clone()))? {
                Route::Middleware(stream) => stream,
                Route::Direct(call) => return Ok(Source::Adapter(Rc::new(call.start(scope).await?))),
            }
        };
        let method = js.call_static(
            &js.global_value("Reflect")?,
            "get",
            &[stream.clone(), async_iterator(js)?],
        )?;
        js.invoke(&method, &stream, &[]).map(Source::Iterable)
    }

    fn dispatch_state(&self) -> JsResult<J> {
        let js = self.js;
        let input = self.get("input")?;
        if !js.is_undefined(&js.get_static(&input, "registry")?) {
            return Ok(js.string(if self.dispatched.get() { "unknown" } else { "not-sent" }));
        }
        let state = js.call_static(&input, "dispatchState", &[])?;
        Ok(js.string(if self.is(&state, "not-sent") {
            "not-sent"
        } else {
            "unknown"
        }))
    }
}

/// Keep the synchronous portion of each model continuation on its current Rust
/// stack. Only host effects and opaque values (including user exceptions) need
/// to cross the runtime boundary. Argument positions are SDK-owned.
fn continue_call<J: Js>(js: J, hooks: &J::Value, key: &str, args: &[J::Value]) -> JsResult<J> {
    use super::{observation_port, usage};
    let support = || support::Support {
        js,
        hooks: hooks.clone(),
    };
    match (key, args) {
        ("createOperationId", []) => observation_port::identifier(js, hooks, 16),
        ("nowMonotonic", []) => support().now(),
        ("openContainedSpan", [port, input, tracker]) => support().span(port.clone(), input.clone(), tracker.clone()),
        ("validateCaptureReceipt", [value, id]) => {
            observation_port::Port { js, api: hooks.clone() }.receipt(value.clone(), id.clone())
        }
        ("applyReceipt", [tracker, receipt, critical]) => {
            support().apply(tracker, receipt, js.truthy(critical))?;
            Ok(js.undefined())
        }
        ("deliverySummary", [port, mode, tracker]) => support().delivery(port, mode, tracker),
        ("safeFailureFromFinish", [chunk, retry]) => support().failure(chunk, retry.clone()),
        ("validateUsageCounters", [value, normalized]) => {
            usage::execute(js, "validate", value.clone(), || Ok(normalized.clone()))
        }
        ("addUsageCounters", [rows]) => usage::execute(js, "add", rows.clone(), || Ok(js.undefined())),
        ("hasUsageCounters", [row]) => usage::execute(js, "has", row.clone(), || Ok(js.undefined())),
        (
            "attemptCoverage"
            | "supplementedCoverage"
            | "invalidAttemptUsage"
            | "modelCallCoverage"
            | "mergeUsageLowerBounds"
            | "usageValidationError"
            | "billedAttemptsWithoutUsage"
            | "finishStatus",
            _,
        ) => counters::execute(js, key, |slot| {
            let index = match slot {
                "0" => 0,
                "1" => 1,
                "2" => 2,
                "3" => 3,
                _ => return Err(js.error("TypeError", "Unknown model accounting field")),
            };
            Ok(args.get(index).cloned().unwrap_or_else(|| js.undefined()))
        }),
        _ => js.invoke(&js.get(hooks, key)?, &js.undefined(), args),
    }
}
