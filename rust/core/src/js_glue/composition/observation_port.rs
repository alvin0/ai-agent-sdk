mod capture;
mod view;

use super::{scalar, to_host};
use crate::composition::{observation, observation_counter};
use crate::js_glue::{
    Js, JsResult,
    callback::callback_with,
    session::{freeze, property},
};
use serde_json::{Value, json};

pub(in crate::js_glue) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let owner = js.get(args, "0")?;
    let resource = js.get(args, "1")?;
    let registrations = js.get(args, "2")?;
    let runtime = js.get(args, "3")?;
    let options = js.get(args, "4")?;
    let port = Port {
        js,
        state: js.record(&[
            ("owner", owner.clone()),
            ("resource", resource.clone()),
            ("hooks", js.get(args, "5")?),
            ("platform", js.get(&runtime, "platform")?),
        ])?,
    };
    js.set(&owner, "resource", &resource)?;
    port.initialize(registrations, runtime, options)?;
    for name in [
        "openSpan",
        "capture",
        "checkpoint",
        "admitTerminal",
        "checkpointTerminal",
        "flush",
        "flushUntil",
        "diagnostics",
        "health",
        "logger",
        "correlatedLogger",
        "integrationEvidenceSnapshot",
        "stagingFailureSnapshot",
        "observationDeadline",
        "stopAdmission",
        "seal",
    ] {
        let method = port.callback(move |port, args| port.dispatch(name, args))?;
        property(js, &owner, name, ("value", method))?;
    }
    port.connect(&owner)?;
    if port.inactive()? {
        js.call(&port.hook_value("inactiveObservationPorts")?, "add", &[owner])?;
    }
    Ok(js.undefined())
}

struct Port<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Port<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }
    fn set(&self, key: &str, value: J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, &value)
    }

    fn call(&self, key: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get(key)?, method, args)
    }

    fn hook_value(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.get("hooks")?, name)
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.invoke(&self.hook_value(name)?, &self.js.undefined(), args)
    }

    fn construct(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.construct(&self.hook_value(name)?, args)
    }

    fn callback(&self, function: impl Fn(Self, &[J::Value]) -> JsResult<J> + 'static) -> JsResult<J> {
        callback_with(self.js, &self.state, move |js, state, args| {
            function(Self { js, state }, args)
        })
    }

    fn flag(&self, key: &str) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.get(key)?))
    }
    fn equals(&self, value: &J::Value, text: &str) -> bool {
        self.js.equal(value, &self.js.string(text))
    }
    fn number(&self, value: &J::Value) -> f64 {
        self.js.numeric(value).unwrap_or(f64::NAN)
    }

    fn sum(&self, left: &J::Value, right: &J::Value) -> J::Value {
        let counter = Value::from(observation_counter(self.number(left), self.number(right)));
        self.js.number(counter.as_f64().unwrap_or_default())
    }

    fn increment(&self, target: &J::Value, key: &str) -> JsResult<J, ()> {
        let js = self.js;
        js.set(target, key, &self.sum(&js.get(target, key)?, &js.number(1.0)))
    }

    fn assign(&self, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.js.global_value("Object")?, "assign", args)
    }

    fn now(&self) -> JsResult<J, f64> {
        Ok(self.number(&self.call("platform", "monotonicNow", &[])?))
    }

    fn deadline(&self) -> JsResult<J> {
        Ok(self.js.number(self.now()? + self.number(&self.get("flushTimeoutMs")?)))
    }

    fn dispatch(self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let arg = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        match name {
            "openSpan" => self.open_span(arg(0)),
            "capture" => self.capture(arg(0)),
            "checkpoint" | "checkpointTerminal" => {
                self.checkpoint(arg(0), arg(1), (name == "checkpointTerminal", None))
            }
            "admitTerminal" => self.call("store", "admitRunRecord", &[arg(0)]),
            "flush" => self.call("scheduler", "flush", &[self.deadline()?, arg(0)]),
            "flushUntil" => self.call("scheduler", "flush", &[arg(0)]),
            "diagnostics" => self.diagnostics(),
            "health" => self.health(),
            "logger" => self.logger(None, arg(0)),
            "correlatedLogger" => self.logger(Some(arg(0)), arg(1)),
            "integrationEvidenceSnapshot" => self.integration_snapshot(),
            "stagingFailureSnapshot" => self.copy_array(self.get("stagingFailures")?),
            "observationDeadline" => js.call(
                &js.global_value("Math")?,
                "min",
                &[
                    arg(0),
                    js.number(self.now()? + self.number(&self.get("shutdownTimeoutMs")?)),
                ],
            ),
            "stopAdmission" => {
                if !self.flag("admissionClosed")? {
                    self.set("admissionClosed", js.boolean(true))?;
                    self.call("scheduler", "stopAdmission", &[])?;
                }
                Ok(js.undefined())
            }
            "seal" => self.seal(),
            _ => Err(js.error("TypeError", "Unknown observation port method")),
        }
    }

    fn seal(&self) -> JsResult<J> {
        if !self.flag("sealed")? {
            self.call("owner", "stopAdmission", &[])?;
            self.set("sealed", self.js.boolean(true))?;
            self.call("scheduler", "seal", &[])?;
            self.call("ring", "seal", &[])?;
        }
        Ok(self.js.undefined())
    }

    fn copy_array(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        freeze(js, js.call(&js.global_value("Array")?, "from", &[input])?)
    }

    fn connect(&self, owner: &J::Value) -> JsResult<J, ()> {
        let checkpoint = self.callback(|port, args| {
            let arg = |i| args.get(i).cloned().unwrap_or_else(|| port.js.undefined());
            let input = arg(0);
            let admission = port.js.get(&input, "admission")?;
            let signal = arg(1);
            port.checkpoint(input, signal, (false, Some(admission)))
        })?;
        self.hook(
            "connectLocalQueue",
            &[owner.clone(), self.get("scheduler")?, self.get("store")?, checkpoint],
        )?;
        Ok(())
    }

    fn inactive(&self) -> JsResult<J, bool> {
        Ok(!self.flag("retain")? && self.js.is_undefined(&self.get("spanBackend")?) && self.direct()?)
    }

    fn direct(&self) -> JsResult<J, bool> {
        let js = self.js;
        for key in ["processors", "redactors"] {
            if self.number(&js.get(&self.get(key)?, "length")?) != 0.0 {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn initialize(&self, registrations: J::Value, runtime: J::Value, options: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let owner = self.get("owner")?;
        let resources = js.get(&runtime, "resources")?;
        let mode = read_default(js, &options, "mode", || Ok(js.string("operational")))?;
        js.set(&owner, "mode", &mode)?;
        let rows = js
            .elements(&registrations)?
            .iter()
            .map(|row| {
                Ok([
                    scalar(js, js.get(row, "requirement")?)?,
                    scalar(js, js.get(row, "boundary")?)?,
                ])
            })
            .collect::<JsResult<J, Vec<_>>>()?;
        let required =
            observation::mode(&json!({"mode": scalar(js, mode)?, "registrations": rows})).map_err(|fault| {
                js.error(
                    "TypeError",
                    fault.get("message").and_then(Value::as_str).unwrap_or_default(),
                )
            })?;
        js.set(&owner, "requiredBoundary", &to_host(js, &required)?)?;
        self.timeout(&options, "flushTimeoutMs")?;
        let minimum = read_default(js, &options, "minimumLogLevel", || Ok(js.string("info")))?;
        let reflect = js.global_value("Reflect")?;
        if !js.truthy(&js.call(&reflect, "has", &[self.hook_value("LOG_LEVEL_RANK")?, minimum.clone()])?) {
            return Err(js.error("TypeError", "Invalid minimum log level"));
        }
        self.set("minimumLevel", minimum)?;
        for name in ["processors", "redactors"] {
            let input = read_default(js, &options, name, || js.array(&[]))?;
            self.set(name, self.copy_array(input)?)?;
        }
        self.set(
            "includeErrorStacks",
            read_default(js, &options, "includeErrorStacks", || Ok(js.boolean(false)))?,
        )?;
        self.set("spanBackend", js.get(&options, "openSpan")?)?;
        self.timeout(&options, "shutdownTimeoutMs")?;
        let counters = ["accepted", "filtered", "dropped", "rejected"].map(|key| (key, js.number(0.0)));
        self.set("integrationEvidence", js.record(&counters)?)?;
        self.set("processorFailures", js.number(0.0))?;
        self.set("stagingFailureCount", js.number(0.0))?;
        self.set("stagingFailures", js.array(&[])?)?;
        self.initialize_delivery(registrations, resources, options)
    }

    fn timeout(&self, options: &J::Value, name: &str) -> JsResult<J, ()> {
        let value = read_default(self.js, options, name, || self.default(name))?;
        self.set(name, self.hook("timeoutValue", &[value])?)
    }

    fn default(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.hook_value("RUNTIME_OBSERVATION_DEFAULTS")?, key)
    }

    fn initialize_delivery(&self, registrations: J::Value, resources: J::Value, options: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let resource = self.get("resource")?;
        let failed = self.callback(|port, args| match args.first() {
            Some(failure) => port.staging_failed(failure.clone()),
            None => Ok(port.js.undefined()),
        })?;
        let staging = self.construct("DeliveryStaging", &[registrations.clone(), failed])?;
        for hook in js.elements(&js.get(&staging, "hooks")?)? {
            if !js.is_undefined(&js.get(&hook, "invoke")?) {
                self.set("stage", js.boolean(true))?;
                break;
            }
        }
        let eviction = self.callback(|port, args| match args.first() {
            Some(entry) => port.evicted(entry),
            None => Ok(port.js.undefined()),
        })?;
        let retain = self.number(&js.get(&registrations, "length")?) > 0.0;
        self.set("retain", js.boolean(retain))?;
        let hooks = js.record(&[("onEvict", eviction), ("retain", js.boolean(retain))])?;
        let store = self.construct(
            "DeliveryQueueStore",
            &[resource.clone(), staging, options.clone(), hooks],
        )?;
        self.set("store", store.clone())?;
        let scheduler_options = js.record(&[
            ("resources", resources),
            ("drainTimeoutMs", self.get("flushTimeoutMs")?),
        ])?;
        let scheduler = self.construct(
            "DeliveryQueueScheduler",
            &[store, resource, registrations, scheduler_options],
        )?;
        self.set("scheduler", scheduler)?;
        let diagnostics = js.object()?;
        for (source, key) in [("diagnosticMaxEvents", "maxEvents"), ("diagnosticMaxBytes", "maxBytes")] {
            if !js.is_undefined(&js.get(&options, source)?) {
                js.set(&diagnostics, key, &js.get(&options, source)?)?;
            }
        }
        if self.direct()? && !self.flag("stage")? {
            let local = self.hook(
                "bindLocalDiagnostics",
                &[
                    self.get("owner")?,
                    self.get("store")?,
                    self.get("resource")?,
                    diagnostics.clone(),
                ],
            )?;
            if !js.is_undefined(&local) {
                return self.set("ring", local);
            }
        }
        self.set("ring", self.construct("DiagnosticRing", &[diagnostics])?)
    }

    fn staging_failed(&self, failure: J::Value) -> JsResult<J> {
        self.increment(&self.state, "stagingFailureCount")?;
        let js = self.js;
        let failures = self.get("stagingFailures")?;
        if js.equal(&js.get(&failures, "length")?, &self.default("stagingFailures")?) {
            js.call(&failures, "splice", &[js.number(0.0), js.number(1.0)])?;
        }
        js.call(&failures, "push", &[failure])?;
        Ok(js.undefined())
    }

    fn evicted(&self, entry: &J::Value) -> JsResult<J> {
        let js = self.js;
        if self.equals(&js.get(entry, "kind")?, "event")
            && js.truthy(&self.hook("eventHasIntegrationEvidence", &[js.get(entry, "item")?])?)
        {
            self.increment(&self.get("integrationEvidence")?, "dropped")?;
        }
        Ok(js.undefined())
    }
}

fn read_default<J: Js>(js: J, target: &J::Value, key: &str, default: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    let value = js.get(target, key)?;
    if js.nullish(&value) { default() } else { Ok(value) }
}
