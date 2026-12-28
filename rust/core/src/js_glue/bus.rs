//! JavaScript object lifetime and callback handling for the observation bus.

mod capture;
mod delivery;
mod health;

use super::{Js, JsResult, Type, promise::promise};
use crate::{io::bridge::sync_policy::Fault, js_json_utf16, observability};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
};

pub(super) fn open<J: Js>(js: J, input: J::Value, hooks: J::Value) -> JsResult<J> {
    let now = js.get(&hooks, "now")?;
    let pacing = js.construct(&js.get(&hooks, "ExporterPacing")?, std::slice::from_ref(&now))?;
    let scope = js.call(&hooks, "createObservationRunScope", &[])?;
    let correlation = health_correlation(js, &hooks, &scope)?;
    let counters = counters(js)?;
    let mode = js.get(&input, "mode")?;
    let mode = if js.nullish(&mode) {
        js.string("operational")
    } else {
        mode
    };
    let mode = js.call(&hooks, "observationPolicy", &[js.string("busMode"), mode])?;
    let resource = js.call(&hooks, "busResource", std::slice::from_ref(&input))?;
    let exporters = js.get(&input, "exporters")?;
    let exporters = if js.nullish(&exporters) {
        js.array(&[])?
    } else {
        exporters
    };
    let registrations = js.call(&hooks, "validateRegistrations", &[mode.clone(), exporters])?;
    let processors = js.call(&hooks, "busProcessors", std::slice::from_ref(&input))?;
    let options = js.call(&hooks, "busOptions", &[input])?;
    let queue = js.construct(&js.get(&hooks, "BusQueue")?, std::slice::from_ref(&options))?;
    let api = js.record(&[("mode", mode.clone()), ("resource", resource.clone())])?;
    let tail = js.call(&js.global_value("Promise")?, "resolve", &[])?;
    let bus = Rc::new(Bus {
        js,
        hooks,
        options,
        mode,
        resource,
        registrations: RefCell::new(registrations),
        processors,
        queue,
        pacing,
        scope,
        correlation,
        counters,
        tail: RefCell::new(tail),
        foreground: Cell::default(),
        drain: RefCell::default(),
        closing: Cell::default(),
        closed: Cell::default(),
        shutdown: RefCell::default(),
        protected_failures: RefCell::default(),
    });
    let drain = bus.create_drain(now)?;
    bus.drain.replace(Some(drain));
    bus.install(&api)?;
    Ok(api)
}

fn health_correlation<J: Js>(js: J, hooks: &J::Value, scope: &J::Value) -> JsResult<J> {
    let id = js.call(hooks, "createOperationId", &[])?;
    let span = js.call(
        hooks,
        "createCoreSpan",
        &[js.record(&[
            ("name", js.string("sdk.integration.request")),
            ("runId", id),
            ("startedAt", js.call(hooks, "observationTimestamp", &[])?),
            ("monotonicMs", js.call(scope, "monotonicMs", &[])?),
        ])?],
    )?;
    js.get(&span, "correlation")
}

fn counters<J: Js>(js: J) -> JsResult<J> {
    let counters = js.object()?;
    for key in [
        "accepted",
        "exported",
        "droppedVerbose",
        "droppedNormal",
        "criticalRejected",
        "processorFailures",
        "exporterFailures",
        "flushTimeouts",
    ] {
        js.set(&counters, key, &js.number(0.0))?;
    }
    js.set(&counters, "requiredFailure", &js.boolean(false))?;
    Ok(counters)
}

struct Bus<J: Js> {
    js: J,
    hooks: J::Value,
    options: J::Value,
    mode: J::Value,
    resource: J::Value,
    registrations: RefCell<J::Value>,
    processors: J::Value,
    queue: J::Value,
    pacing: J::Value,
    scope: J::Value,
    correlation: J::Value,
    counters: J::Value,
    tail: RefCell<J::Value>,
    foreground: Cell<u32>,
    drain: RefCell<Option<J::Value>>,
    closing: Cell<bool>,
    closed: Cell<bool>,
    shutdown: RefCell<Option<J::Value>>,
    protected_failures: RefCell<HashSet<String>>,
}

impl<J: Js> Bus<J> {
    fn registrations(&self) -> J::Value {
        self.registrations.borrow().clone()
    }

    fn install(self: &Rc<Self>, api: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        for name in [
            "capture",
            "checkpoint",
            "openSpan",
            "health",
            "logger",
            "flush",
            "shutdown",
        ] {
            let bus = Rc::clone(self);
            let method = js.function(move |[input, signal, _]| bus.dispatch(name, input, signal))?;
            js.set(api, name, &method)?;
        }
        Ok(())
    }

    fn dispatch(self: &Rc<Self>, name: &str, input: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "capture" => self.capture(input),
            "checkpoint" => promise(js, |scope| Rc::clone(self).checkpoint(scope, input, signal)),
            "openSpan" => self.open_span(input),
            "health" => self.health(),
            "logger" => self.logger(input),
            "flush" => self.flush(input),
            "shutdown" => self.shutdown(input),
            _ => Err(js.error("TypeError", "Unknown observation method")),
        }
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, name, args)
    }

    fn option(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.options, name)
    }

    fn policy(&self, name: &str, input: J::Value) -> JsResult<J> {
        self.with_policy(name, input, |kind, _| Err(self.invalid_effect(kind)))
    }

    fn with_policy(
        &self,
        name: &str,
        input: J::Value,
        dispatch: impl Fn(&str, J::Value) -> JsResult<J>,
    ) -> JsResult<J> {
        let js = self.js;
        let input = self.effect_input(input)?;
        let mut failure = None;
        let result = observability::dispatch(name, &input, &mut |kind, payload| match self
            .effect_value(&payload)
            .and_then(|payload| dispatch(kind, payload))
            .and_then(|value| self.effect_input(value))
        {
            Ok(value) => Ok(value),
            Err(error) => {
                failure = Some(error);
                Err(Fault::new("Error", "JavaScript observation effect failed"))
            }
        });
        match result {
            Ok(value) => self.effect_value(&value),
            Err(fault) => Err(failure.unwrap_or_else(|| js.error(fault.kind(), &fault.message))),
        }
    }

    fn effect_input(&self, value: J::Value) -> JsResult<J, Value> {
        let js = self.js;
        match js.type_of(&value) {
            Type::Undefined | Type::Null => Ok(Value::Null),
            Type::Boolean => Ok(Value::Bool(js.truthy(&value))),
            _ => {
                let encoded = js.text(&js.stringify(value)?).unwrap_or_default();
                serde_json::from_str(&js_json_utf16::encode(&encoded))
                    .map_err(|error| js.error("SyntaxError", &error.to_string()))
            }
        }
    }

    fn effect_value(&self, value: &Value) -> JsResult<J> {
        let js = self.js;
        match value {
            Value::Null => Ok(js.null()),
            Value::Bool(value) => Ok(js.boolean(*value)),
            Value::Number(number) => Ok(js.number(number.as_f64().unwrap_or_default())),
            _ => js.parse(js.string(&js_json_utf16::decode_with(value.to_string(), true))),
        }
    }

    fn sync_effect(&self, name: &str, callback: J::Value) -> JsResult<J> {
        self.hook("observationEffect", &[self.js.string(name), callback])
    }

    fn indexed(&self, values: &J::Value, index: J::Value) -> JsResult<J> {
        let js = self.js;
        let key = js.global_call("String", &[index])?;
        js.get(values, &js.text(&key).unwrap_or_default())
    }

    fn is(&self, value: &J::Value, tag: &str) -> bool {
        self.js.equal(value, &self.js.string(tag))
    }

    fn freeze(&self, value: J::Value) -> JsResult<J> {
        self.js.call(&self.js.global_value("Object")?, "freeze", &[value])
    }

    fn increment(&self, name: &str) -> JsResult<J, ()> {
        let js = self.js;
        let value = js.numeric(&js.get(&self.counters, name)?).unwrap_or_default();
        js.set(&self.counters, name, &js.number(value + 1.0))
    }

    fn nullish_default(&self, value: J::Value, replacement: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
        if self.js.nullish(&value) {
            replacement()
        } else {
            Ok(value)
        }
    }

    fn drain(&self, action: &str) -> JsResult<J> {
        let value = self.drain.borrow().clone();
        if let Some(drain) = value {
            self.js.call(&drain, action, &[])
        } else {
            Ok(self.js.undefined())
        }
    }

    fn logger(self: &Rc<Self>, context: J::Value) -> JsResult<J> {
        let js = self.js;
        let bus = Rc::clone(self);
        let emit = js.function(move |[event, _, _]| {
            bus.capture(event)?;
            Ok(js.undefined())
        })?;
        self.hook(
            "createBusLogger",
            &[
                js.record(&[
                    ("minimumLevel", self.option("minimumLogLevel")?),
                    ("resource", self.resource.clone()),
                    ("emit", emit),
                ])?,
                context,
            ],
        )
    }

    fn invalid_effect(&self, effect: &str) -> J::Error {
        self.js
            .error("Error", &format!("Unknown observation bus effect '{effect}'"))
    }
}
