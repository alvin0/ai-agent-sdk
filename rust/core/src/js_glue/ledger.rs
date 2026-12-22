mod initialize;
mod model;
mod operation;
mod terminal;

use super::{
    Js, JsResult,
    callback::callback_with,
    composition::{from_host, to_host},
    promise::promise,
    session::{freeze, property},
};
use crate::{accounting::lifecycle::RunLifecycle, io::bridge::policy::Fault};
use operation::Operations;
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let owner = js.get(args, "0")?;
    let options = js.get(args, "1")?;
    let target = js.get(args, "2")?;
    js.set(&target, "terminalAuditFailure", &js.boolean(false))?;
    let state = js.record(&[("owner", target.clone()), ("hooks", js.get(args, "3")?)])?;
    let ledger = Ledger {
        js,
        state,
        owned: Rc::default(),
    };
    ledger.initialize(&options)?;
    for key in ["runId", "traceId", "modelInvocation", "mode"] {
        js.set(&target, key, &ledger.get(key)?)?;
    }
    for name in [
        "startOperation",
        "endOperation",
        "recordModelCall",
        "recordError",
        "finalize",
    ] {
        let owned = Rc::clone(&ledger.owned);
        let method = callback_with(js, &ledger.state, move |js, state, args| {
            Ledger {
                js,
                state,
                owned: Rc::clone(&owned),
            }
            .dispatch(name, args)
        })?;
        property(js, &owner, name, ("value", method))?;
    }
    let usage = callback_with(js, &ledger.state, |js, state, _| js.get(&state, "usageStop"))?;
    property(js, &owner, "usageStop", ("get", usage))?;
    Ok(js.undefined())
}

struct Ledger<J: Js> {
    js: J,
    state: J::Value,
    owned: Rc<Owned<J>>,
}

struct Owned<J: Js> {
    lifecycle: RefCell<RunLifecycle>,
    operations: RefCell<Operations<J>>,
    observes: Cell<bool>,
    max_tool_calls: Cell<f64>,
    max_serialized_bytes: Cell<f64>,
}

impl<J: Js> Default for Owned<J> {
    fn default() -> Self {
        Self {
            lifecycle: RefCell::default(),
            operations: RefCell::default(),
            observes: Cell::new(true),
            max_tool_calls: Cell::new(f64::INFINITY),
            max_serialized_bytes: Cell::new(f64::INFINITY),
        }
    }
}

impl<J: Js> Ledger<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn set(&self, key: &str, value: J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, &value)
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&self.get("hooks")?, name)?, &js.undefined(), args)
    }

    fn call(&self, key: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get(key)?, method, args)
    }

    fn field(&self, key: &str, field: &str) -> JsResult<J> {
        self.js.get(&self.get(key)?, field)
    }

    fn effect(&self, key: &str) -> JsResult<J, Value> {
        from_host(self.js, self.get(key)?)
    }

    fn fallback(&self, value: J::Value, default: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
        if self.js.nullish(&value) { default() } else { Ok(value) }
    }

    fn dispatch(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let arg = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        match name {
            "startOperation" => self.start_operation(arg(0), arg(1)),
            "endOperation" => self.end_operation(arg(0), arg(1), arg(2)),
            "recordModelCall" => {
                let ledger = Self {
                    js,
                    state: self.state.clone(),
                    owned: Rc::clone(&self.owned),
                };
                let (report, request) = (arg(0), arg(1));
                promise(js, |_| async move { ledger.record_model(&report, request) })
            }
            "recordError" => {
                self.record_error(arg(0))?;
                Ok(js.undefined())
            }
            "finalize" => self.finalize([arg(0), arg(1), arg(2)]),
            _ => Err(js.error("TypeError", "Unknown ledger host method")),
        }
    }

    fn clock(&self) -> JsResult<J, [J::Value; 2]> {
        let js = self.js;
        Ok([
            js.call(&js.new_instance("Date", &[])?, "toISOString", &[])?,
            self.call("scope", "monotonicMs", &[])?,
        ])
    }

    fn elapsed(&self, start: &J::Value, end: &J::Value) -> f64 {
        let js = self.js;
        js.numeric(end).unwrap_or(f64::NAN) - js.numeric(start).unwrap_or(f64::NAN)
    }

    fn duration(&self, start: &J::Value, end: &J::Value) -> J::Value {
        let elapsed = self.elapsed(start, end);
        self.js.number(if elapsed <= 0.0 { 0.0 } else { elapsed })
    }

    fn open_span(&self, input: J::Value) -> JsResult<J> {
        self.hook("openSpan", &[self.get("port")?, input, self.get("tracker")?])
    }

    fn event(&self, name: &str, phase: &str, [correlation, data]: [J::Value; 2]) -> JsResult<J> {
        let js = self.js;
        let input = js.record(&[
            ("name", js.string(name)),
            ("phase", js.string(phase)),
            ("correlation", correlation),
            ("data", data),
        ])?;
        self.hook("ledgerEvent", &[self.get("scope")?, self.get("resource")?, input])
    }

    fn emit(&self, name: &str, phase: &str, data: [J::Value; 2]) -> JsResult<J, ()> {
        if self.owned.observes.get() {
            self.capture(self.event(name, phase, data)?)
        } else {
            self.reserve_sequence()
        }
    }

    fn reserve_sequence(&self) -> JsResult<J, ()> {
        self.call("scope", "nextSequence", &[])?;
        Ok(())
    }

    fn capture(&self, event: J::Value) -> JsResult<J, ()> {
        if !self.owned.observes.get() {
            return Ok(());
        }
        let mut raw = self.js.undefined();
        let result = self.run("ledgerCapture", Value::Null, |_, _| {
            // int32y model-call-config.ts:30
            raw = self.js.call_labeled(
                &self.get("port")?,
                ("capture", "port.capture"),
                std::slice::from_ref(&event),
            )?;
            Ok(Value::Null)
        });
        if let Err(error) = result.and_then(|_| self.receipt(&event, raw)) {
            self.delivery_error(error)?;
        }
        Ok(())
    }

    fn receipt(&self, event: &J::Value, raw: J::Value) -> JsResult<J> {
        let receipt = self.hook("validateCaptureReceipt", &[raw, self.js.get(event, "eventId")?])?;
        self.hook("applyReceipt", &[self.get("tracker")?, receipt.clone()])?;
        Ok(receipt)
    }

    fn adjust(&self, key: &str, change: f64) -> JsResult<J, ()> {
        let js = self.js;
        let tracker = self.get("tracker")?;
        let value = js.numeric(&js.get(&tracker, key)?).unwrap_or_default();
        js.set(&tracker, key, &js.number(value + change))
    }

    fn delivery_error(&self, error: J::Error) -> JsResult<J, ()> {
        self.adjust("rejected", 1.0)?;
        self.last_failure(self.hook("safeErrorRecord", &[self.js.caught(error)?])?)
    }

    fn last_failure(&self, error: J::Value) -> JsResult<J, ()> {
        self.js.set(&self.get("tracker")?, "lastFailure", &error)
    }

    fn record_error(&self, error: J::Value) -> JsResult<J, ()> {
        self.call("errors", "push", &[self.hook("safeErrorRecord", &[error])?])?;
        Ok(())
    }

    fn charge(&self, value: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let limit = self.owned.max_serialized_bytes.get();
        self.run("ledgerCharge", json!(limit), |_, _| {
            let bytes = match self.hook("ledgerSerializedBytes", std::slice::from_ref(&value)) {
                Ok(bytes) => bytes,
                Err(error) => {
                    js.caught(error)?;
                    self.hook(
                        "ledgerLimit",
                        &[js.string("run ledger state could not be represented as JSON")],
                    )?
                }
            };
            let bytes = js.numeric(&bytes).unwrap_or(f64::NAN);
            Ok(Value::Bool(self.owned.lifecycle.borrow_mut().charge(bytes, limit)))
        })?;
        Ok(())
    }

    fn run(
        &self,
        name: &str,
        input: Value,
        mut effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
    ) -> JsResult<J, Value> {
        let js = self.js;
        let mut errors = Vec::new();
        let result = crate::agent_policy::dispatch(name, &input, &mut |kind, payload| {
            let answer = match kind {
                "closed" => Ok(Value::Bool(self.owned.lifecycle.borrow().closed())),
                "strict" => self.effect("defectMode").map(|mode| json!(mode == "test")),
                "limit" => to_host(js, &payload)
                    .and_then(|message| self.hook("ledgerLimit", &[message]))
                    .map(|_| Value::Null),
                "throwDefect" | "reportDefect" => self.defect(kind, &payload),
                _ => effect(kind, payload),
            };
            answer.map_err(|error| {
                let handle = u32::try_from(errors.len()).ok();
                errors.push(Some(error));
                Fault {
                    handle,
                    ..Fault::new("Error", "Ledger host effect failed")
                }
            })
        });
        result.map_err(|fault| {
            fault
                .handle
                .and_then(|id| usize::try_from(id).ok())
                .and_then(|id| errors.get_mut(id))
                .and_then(Option::take)
                .unwrap_or_else(|| self.policy_error(fault))
        })
    }

    fn policy_error(&self, fault: Fault) -> J::Error {
        let js = self.js;
        let class = match fault.name {
            "TypeError" | "RangeError" => fault.name,
            _ => "Error",
        };
        match to_host(js, &json!(fault.message)).and_then(|message| js.new_instance(class, &[message])) {
            Ok(error) => js.throw(error),
            Err(error) => error,
        }
    }

    fn defect(&self, kind: &str, message: &Value) -> JsResult<J, Value> {
        let js = self.js;
        if kind == "reportDefect" {
            self.owned.lifecycle.borrow_mut().defect();
        }
        let error = js.construct(
            &self.field("hooks", "AgentSdkError")?,
            &[to_host(js, message)?, js.string("LEDGER_STATE_INVALID")],
        )?;
        if kind == "throwDefect" {
            return Err(js.throw(error));
        }
        let error = self.hook("safeErrorRecord", &[error])?;
        self.call("errors", "push", std::slice::from_ref(&error))?;
        let data = js.record(&[
            ("observerId", js.string("agent-run-ledger")),
            ("failureKind", js.string("state-machine")),
            ("counter", self.field("errors", "length")?),
            ("error", self.hook("errorData", &[error])?),
        ])?;
        self.emit(
            "sdk.observer.failure",
            "point",
            [self.field("runSpan", "correlation")?, data],
        )?;
        Ok(Value::Null)
    }

    fn array_from(&self, iterable: J::Value) -> JsResult<J> {
        self.js.call(&self.js.global_value("Array")?, "from", &[iterable])
    }
}
