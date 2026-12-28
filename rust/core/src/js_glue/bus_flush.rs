use super::{Js, JsResult, leaf_effect as effect, promise, run_task};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get(args, "0")?).unwrap_or_default();
    let first = js.get(args, "1")?;
    let second = js.get(args, "2")?;
    let third = js.get(args, "3")?;
    match action.as_str() {
        "flush" => {
            let control = js.get(args, "4")?;
            let hooks = js.get(args, "5")?;
            let resources = FlushResources {
                js,
                value: first,
                hooks,
            };
            promise::promise(js, |scope| async move {
                flush(&scope, resources, [second, third, control]).await
            })
        }
        "stepExporterIds" => {
            let pressured = js.truthy(&third);
            let mut eligible = Vec::new();
            for row in js.elements(&first)? {
                let id = exporter_id(js, &row)?;
                let paused = js.truthy(&js.call_static(&second, "paused", std::slice::from_ref(&id))?);
                let down = paused
                    && pressured
                    && best_effort(js, &row)?
                    && js.truthy(&js.call_static(&second, "down", std::slice::from_ref(&id))?);
                let facts = usize::from(paused) | (usize::from(down) * 6) | (usize::from(pressured) * 8);
                if crate::delivery::scheduler::exporter_eligibility(facts) & 1 != 0 {
                    eligible.push(row);
                }
            }
            let ids: JsResult<J, Vec<_>> = eligible.iter().map(|row| exporter_id(js, row)).collect();
            js.array(&ids?)
        }
        "pausedResumeAt" => {
            let ids: JsResult<J, Vec<_>> = js.elements(&first)?.iter().map(|row| exporter_id(js, row)).collect();
            let backlog = js.function(move |[id, _, _]| {
                let status = js.call_static(&third, "backlog", &[id])?;
                Ok(js.boolean(
                    js.numeric(&js.get_static(&status, "events")?)
                        .is_some_and(|value| value > 0.0),
                ))
            })?;
            js.call_static(&second, "earliestResume", &[js.array(&ids?)?, backlog])
        }
        _ => Err(js.error("TypeError", "Unknown observation delivery operation")),
    }
}

async fn flush<J: Js>(
    scope: &promise::Scope<J>,
    resources: FlushResources<J>,
    [targets, timeout, control]: [J::Value; 3],
) -> JsResult<J> {
    let js = resources.js;
    let before = resources.counter("exported")?;
    let external = js.get_static(&control, "external")?;
    let deadline = resources.hook("deadlineSignal", &[timeout, external])?;
    let signal = js.get_static(&deadline, "signal")?;
    let state = Rc::new(Flush {
        js,
        resources,
        control,
        targets,
        signal,
        registration: RefCell::new(js.undefined()),
        entries: RefCell::new(js.undefined()),
        batch: RefCell::new(js.undefined()),
    });
    let result = state.deliver(scope, before).await;
    js.call_static(&deadline, "clear", &[])?;
    result
}

struct FlushResources<J: Js> {
    js: J,
    value: J::Value,
    hooks: J::Value,
}

impl<J: Js> FlushResources<J> {
    fn field(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.value, key)
    }

    fn call(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.invoke(&self.field(name)?, &self.js.undefined(), args)
    }

    fn hook(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.call_static(&self.hooks, name, args)
    }

    fn counter(&self, key: &'static str) -> JsResult<J, f64> {
        Ok(self
            .js
            .numeric(&self.js.get_static(&self.field("counters")?, key)?)
            .unwrap_or(f64::NAN))
    }
}

struct Flush<J: Js> {
    js: J,
    resources: FlushResources<J>,
    targets: J::Value,
    control: J::Value,
    signal: J::Value,
    registration: RefCell<J::Value>,
    entries: RefCell<J::Value>,
    batch: RefCell<J::Value>,
}

impl<J: Js> Flush<J> {
    async fn deliver(self: &Rc<Self>, scope: &promise::Scope<J>, before: f64) -> JsResult<J> {
        let js = self.js;
        let state = Rc::clone(self);
        let mut callbacks = super::callback::CallbackScope::new(js);
        let call =
            callbacks.function(move |[name, value, _]| state.effect(&js.text(&name).unwrap_or_default(), value))?;
        let state = Rc::clone(self);
        let failure = callbacks.function(move |[value, _, resolve]| state.failure(&value, &resolve))?;
        let errors = js.new_instance("Map", &[])?;
        js.call_static(&errors, "set", &[js.string("recordFailure"), failure])?;
        let host = js.record(&[("call", call)])?;
        let options = js.record(&[("errorCallbacks", errors)])?;
        let facts = js.record(&[
            (
                "background",
                js.boolean(js.equal(&js.get_static(&self.control, "background")?, &js.boolean(true))),
            ),
            (
                "registrations",
                js.get_static(&self.resources.field("registrations")?, "length")?,
            ),
        ])?;
        let task = self
            .resources
            .hook("observationTask", &[js.string("flush"), js.stringify(facts)?])?;
        let args = js.array(&[task, host, options])?;
        let result = scope.wait_result(run_task(js, args)).await?;
        let mut facts = effect::encode(js, result)?;
        if let Some(facts) = facts.as_object_mut() {
            facts.extend([
                (
                    "pending".into(),
                    effect::encode(js, self.queue("targetPending", std::slice::from_ref(&self.targets))?)?,
                ),
                ("required".into(), effect::encode(js, self.required()?)?),
                (
                    "exportedEvents".into(),
                    json!(self.resources.counter("exported")? - before),
                ),
                (
                    "rejectedCritical".into(),
                    json!(self.resources.counter("criticalRejected")?),
                ),
            ]);
        }
        let result = effect::observation(js, "busFlushOutcome", &facts, |_, _| Ok(Value::Null))?;
        self.resources.hook("deepFreeze", &[effect::decode(js, &result)?])
    }

    fn required(&self) -> JsResult<J> {
        let js = self.js;
        let mut ids = Vec::new();
        for registration in js.elements(&self.resources.field("registrations")?)? {
            if js.text(&js.get_static(&registration, "requirement")?).as_deref() == Some("required") {
                ids.push(exporter_id(js, &registration)?);
            }
        }
        js.array(&ids)
    }

    fn effect(&self, name: &str, input: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "removeWithoutExporters" => {
                let entries = self.queue("select", &[js.string("target"), self.targets.clone()])?;
                for entry in js.elements(&entries)? {
                    self.resources.call("removeEntry", &[entry, js.boolean(false)])?;
                }
                Ok(js.undefined())
            }
            "selectExporter" => {
                let key = js.text(&js.global_call("String", &[input])?).unwrap_or_default();
                let registration = js.get(&self.resources.field("registrations")?, &key)?;
                self.registration.replace(registration);
                self.id()
            }
            "paused" => self.pacing("paused", &[self.id()?]),
            "down" => self.pacing("down", &[self.id()?]),
            "tentative" => self.pacing("tentative", &[self.id()?]),
            "bestEffort" => Ok(js.boolean(best_effort(js, &self.registration_value())?)),
            "pressure" => self.resources.call("underPressure", &[]),
            "shed" => self.settle(self.select("target")?, false),
            "selectBatch" => {
                let entries = self.select("batch")?;
                let length = js.get_static(&entries, "length")?;
                self.entries.replace(entries);
                Ok(js.boolean(js.numeric(&length).is_some_and(|value| value > 0.0)))
            }
            "yield" => {
                Ok(js.boolean(js.equal(&js.opt_call(&self.control, "yieldBeforeBatch", &[])?, &js.boolean(true))))
            }
            "abortState" => self.abort_state(),
            "createBatch" => self.create_batch(),
            "export" => self.export(),
            "acknowledge" => self.acknowledge(),
            "settleFailed" => self.settle(self.entries_value(), false),
            "endFlush" => self.end_flush(&input),
            _ => Err(js.error("Error", "Unknown observation flush effect")),
        }
    }

    fn registration_value(&self) -> J::Value {
        self.registration.borrow().clone()
    }
    fn entries_value(&self) -> J::Value {
        self.entries.borrow().clone()
    }

    fn queue(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.call_static(&self.resources.field("queue")?, name, args)
    }

    fn pacing(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.call_static(&self.resources.field("pacing")?, name, args)
    }

    fn id(&self) -> JsResult<J> {
        exporter_id(self.js, &self.registration_value())
    }

    fn select(&self, kind: &str) -> JsResult<J> {
        self.queue("select", &[self.js.string(kind), self.targets.clone(), self.id()?])
    }

    fn settle(&self, entries: J::Value, exported: bool) -> JsResult<J> {
        let js = self.js;
        for entry in js.elements(&entries)? {
            if js.truthy(&self.queue("settle", &[entry.clone(), self.id()?])?) {
                self.resources.call("removeEntry", &[entry, js.boolean(exported)])?;
            }
        }
        Ok(js.undefined())
    }

    fn abort_state(&self) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.get_static(&self.signal, "aborted")?) {
            Ok(js.string(if self.timed_out()? { "timeout" } else { "aborted" }))
        } else {
            Ok(js.null())
        }
    }

    fn timed_out(&self) -> JsResult<J, bool> {
        Ok(self.js.truthy(
            &self
                .resources
                .hook("isTimeoutAbort", std::slice::from_ref(&self.signal))?,
        ))
    }

    fn create_batch(&self) -> JsResult<J> {
        let js = self.js;
        let id = self.resources.hook("createOperationId", &[])?;
        let timestamp = self.resources.hook("observationTimestamp", &[])?;
        let events: JsResult<J, Vec<_>> = js
            .elements(&self.entries_value())?
            .iter()
            .map(|entry| js.get_static(entry, "event"))
            .collect();
        let batch = js.record(&[
            ("schemaVersion", js.number(1.0)),
            ("batchId", id.clone()),
            ("createdAt", timestamp),
            ("events", js.array(&events?)?),
        ])?;
        self.batch.replace(self.resources.hook("deepFreeze", &[batch])?);
        Ok(id)
    }

    fn export(&self) -> JsResult<J> {
        let js = self.js;
        let batch = self.batch.borrow().clone();
        let exporter = js.get_static(&self.registration_value(), "exporter")?;
        let result = js.call_static(&exporter, "export", &[batch.clone(), self.signal.clone()]);
        let signal = self.signal.clone();
        let race = js.get_static(&self.resources.hooks, "raceAbort")?;
        promise::promise(js, move |scope| async move {
            let pending = js.call_static(&js.global_value("Promise")?, "resolve", &[result?])?;
            let ack = scope
                .wait_result(js.invoke(&race, &js.undefined(), &[pending, signal]))
                .await?;
            let id = js.get_static(&ack, "batchId")?;
            if js.equal(&id, &js.get_static(&batch, "batchId")?) {
                js.record(&[
                    ("batchId", id),
                    (
                        "accepted",
                        js.boolean(js.equal(&js.get_static(&ack, "accepted")?, &js.boolean(true))),
                    ),
                ])
            } else {
                js.object()
            }
        })
    }

    fn acknowledge(&self) -> JsResult<J> {
        let js = self.js;
        self.pacing("delivered", &[self.id()?])?;
        let timestamp = self.resources.hook("observationTimestamp", &[])?;
        js.set(&self.resources.field("counters")?, "lastExportAt", &timestamp)?;
        self.settle(self.entries_value(), true)?;
        self.resources.call("notifyHealth", &[])
    }

    fn end_flush(&self, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.pacing("failed", &[js.get_static(input, "failures")?])?;
        let timed_out = self.timed_out()?;
        if timed_out && !js.truthy(&js.get_static(input, "background")?) {
            let counters = self.resources.field("counters")?;
            js.set(
                &counters,
                "flushTimeouts",
                &js.number(self.resources.counter("flushTimeouts")? + 1.0),
            )?;
            let error = self.resources.hook(
                "safeFailure",
                &[
                    js.get_static(&self.signal, "reason")?,
                    js.string("observation flush timed out"),
                ],
            )?;
            js.set(&counters, "lastFailure", &error)?;
            self.resources.call("notifyHealth", &[])?;
        }
        Ok(js.boolean(timed_out))
    }

    fn failure(&self, value: &J::Value, resolve: &J::Value) -> JsResult<J> {
        let js = self.js;
        let error = if js.truthy(&js.get_static(value, "invalid")?) {
            let exporter = js.text(&js.get_static(value, "exporter")?).unwrap_or_default();
            js.new_instance(
                "TypeError",
                &[js.string(&format!(
                    "observation exporter {exporter} returned an invalid acknowledgment"
                ))],
            )?
        } else {
            js.invoke(resolve, &js.undefined(), &[js.get_static(value, "error")?])?
        };
        self.resources
            .call("recordExporterFailure", &[self.registration_value(), error])
    }
}

fn exporter_id<J: Js>(js: J, registration: &J::Value) -> JsResult<J> {
    js.get_static(&js.get_static(registration, "exporter")?, "id")
}

fn best_effort<J: Js>(js: J, registration: &J::Value) -> JsResult<J, bool> {
    Ok(js.text(&js.get_static(registration, "requirement")?).as_deref() == Some("best-effort"))
}
