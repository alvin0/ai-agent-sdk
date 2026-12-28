use super::Bus;
use crate::js_glue::{Js, JsResult};
use std::{cell::RefCell, rc::Rc};

struct Capture<J: Js> {
    event: J::Value,
    processed: RefCell<J::Value>,
    entry: RefCell<J::Value>,
    failure: RefCell<J::Value>,
}

struct Processor<J: Js> {
    event: J::Value,
    privacy: J::Value,
    current: RefCell<J::Value>,
    next: RefCell<J::Value>,
    processor: RefCell<J::Value>,
}

struct Admission<J: Js> {
    event: J::Value,
    bytes: J::Value,
    protected: bool,
    entry: RefCell<J::Value>,
    candidate: RefCell<J::Value>,
}

struct Stage<J: Js> {
    entry: J::Value,
    event: J::Value,
    registration: RefCell<J::Value>,
    failure: RefCell<J::Value>,
}

impl<J: Js> Bus<J> {
    pub(super) fn capture(self: &Rc<Self>, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = Capture {
            event,
            processed: RefCell::new(js.undefined()),
            entry: RefCell::new(js.undefined()),
            failure: RefCell::new(js.undefined()),
        };
        let bus = Rc::clone(self);
        let receipt = self.with_policy("busCapture", js.null(), move |kind, input| {
            bus.capture_effect(&state, kind, input)
        })?;
        self.freeze(receipt)
    }

    fn capture_effect(self: &Rc<Self>, state: &Capture<J>, kind: &str, input: J::Value) -> JsResult<J> {
        let js = self.js;
        match kind {
            "eventId" => self.hook("eventIdOf", std::slice::from_ref(&state.event)),
            "closed" => Ok(js.boolean(self.closing.get() || self.closed.get())),
            "prepare" => match self.prepare_event(state.event.clone(), false) {
                Ok(event) => {
                    state.processed.replace(event);
                    Ok(js.boolean(true))
                }
                Err(error) => {
                    state.failure.replace(js.caught(error)?);
                    Ok(js.boolean(false))
                }
            },
            "processorFailure" => {
                let error = state.failure.borrow().clone();
                self.increment("processorFailures")?;
                self.set_failure(&error, "observation processor failed")?;
                self.notify_health();
                self.record_failure(("processor:capture", "observation processor failed"), &error, true)?;
                Ok(js.null())
            }
            "enqueue" => {
                let (captured, entry) = self.enqueue_event(state.processed.borrow().clone(), false)?;
                state.entry.replace(entry.clone());
                js.record(&[("captured", captured), ("entry", js.boolean(!js.is_undefined(&entry)))])
            }
            "stage" => self.stage_exporters(state.entry.borrow().clone(), input),
            "drain" => {
                self.drain("request")?;
                Ok(js.null())
            }
            _ => Err(self.invalid_effect(kind)),
        }
    }

    pub(super) fn prepare_event(self: &Rc<Self>, event: J::Value, protected: bool) -> JsResult<J> {
        let js = self.js;
        let redactors = self.nullish_default(self.option("redactors")?, || js.array(&[]))?;
        let privacy = js.record(&[
            ("content", self.option("content")?),
            ("redactors", redactors),
            ("includeErrorStacks", self.option("includeErrorStacks")?),
        ])?;
        let state = Rc::new(Processor {
            event,
            privacy,
            current: RefCell::new(js.undefined()),
            next: RefCell::new(js.undefined()),
            processor: RefCell::new(js.undefined()),
        });
        let input = js.record(&[
            ("protected", js.boolean(protected)),
            ("processors", js.get(&self.processors, "length")?),
        ])?;
        let bus = Rc::clone(self);
        let callback = Rc::clone(&state);
        self.with_policy("busApplyProcessors", input, move |kind, index| {
            bus.processor_effect(&callback, kind, index)
        })?;
        Ok(state.current.borrow().clone())
    }

    fn processor_effect(&self, state: &Processor<J>, kind: &str, index: J::Value) -> JsResult<J> {
        let js = self.js;
        match kind {
            "sanitize" => {
                let event = self.hook(
                    "sanitizeObservationEvent",
                    &[state.event.clone(), state.privacy.clone()],
                )?;
                state.current.replace(event);
                Ok(js.null())
            }
            "transform" => {
                let processor = self.indexed(&self.processors, index)?;
                state.processor.replace(processor.clone());
                let current = state.current.borrow().clone();
                let next = js.call(&processor, "transform", &[current])?;
                state.next.replace(next.clone());
                Ok(js.boolean(!js.is_undefined(&next)))
            }
            "sanitizeReplacement" => {
                let next = state.next.borrow().clone();
                let event = self.hook("sanitizeObservationEvent", &[next, state.privacy.clone()])?;
                let current = state.current.borrow().clone();
                let valid = self.hook("sameEnvelope", &[current, event.clone()])?;
                if js.truthy(&valid) {
                    state.current.replace(event);
                }
                Ok(valid)
            }
            "id" => {
                let processor = state.processor.borrow().clone();
                js.get(&processor, "id")
            }
            _ => Err(self.invalid_effect(kind)),
        }
    }

    pub(super) fn enqueue_event(
        self: &Rc<Self>,
        event: J::Value,
        protected: bool,
    ) -> JsResult<J, (J::Value, J::Value)> {
        let js = self.js;
        let bytes = self.hook("serializedEventBytes", std::slice::from_ref(&event))?;
        let state = Rc::new(Admission {
            event,
            bytes: bytes.clone(),
            protected,
            entry: RefCell::new(js.undefined()),
            candidate: RefCell::new(js.undefined()),
        });
        let input = js.record(&[
            ("bytes", bytes),
            ("maxBatchBytes", self.option("maxBatchBytes")?),
            ("maxQueueBytes", self.option("maxQueueBytes")?),
            (
                "retain",
                js.boolean(js.truthy(&js.get(&self.registrations(), "length")?)),
            ),
            ("protected", js.boolean(protected)),
        ])?;
        let bus = Rc::clone(self);
        let callback = Rc::clone(&state);
        let captured = self.with_policy("busEnqueue", input, move |kind, payload| {
            bus.admission_effect(&callback, kind, payload)
        })?;
        Ok((self.freeze(captured)?, state.entry.borrow().clone()))
    }

    fn admission_effect(self: &Rc<Self>, state: &Admission<J>, kind: &str, payload: J::Value) -> JsResult<J> {
        let js = self.js;
        match kind {
            "eventId" => js.get(&state.event, "eventId"),
            "admission" => {
                let action = js.call(&self.queue, "admission", std::slice::from_ref(&state.bytes))?;
                let tag = if js.equal(&action, &js.boolean(true)) {
                    "fits"
                } else if js.is_undefined(&action) {
                    "full"
                } else {
                    "evict"
                };
                state.candidate.replace(action);
                Ok(js.string(tag))
            }
            "evict" => {
                let candidate = state.candidate.borrow().clone();
                self.remove_entry(candidate.clone(), false)?;
                js.get(&js.get(&candidate, "event")?, "priority")
            }
            "dropped" => {
                let name = if self.is(&payload, "verbose") {
                    "droppedVerbose"
                } else {
                    "droppedNormal"
                };
                self.increment(name)?;
                Ok(js.null())
            }
            "capacityRejected" => {
                self.reject_critical(&state.event)?;
                let error = js.new_instance("RangeError", &[js.string("capacity")])?;
                self.set_failure(&error, "observation queue capacity exhausted")?;
                Ok(js.null())
            }
            "accepted" => {
                self.increment("accepted")?;
                Ok(js.null())
            }
            "insert" => self.insert_entry(state),
            "notify" => {
                self.notify_health();
                Ok(js.null())
            }
            _ => Err(self.invalid_effect(kind)),
        }
    }

    fn insert_entry(&self, state: &Admission<J>) -> JsResult<J> {
        let js = self.js;
        let id = js.function(move |[registration, _, _]| js.get(&js.get(&registration, "exporter")?, "id"))?;
        let ids = js.call(&self.registrations(), "map", &[id])?;
        let entry = js.record(&[
            ("event", state.event.clone()),
            ("bytes", state.bytes.clone()),
            ("protected", js.boolean(state.protected)),
            ("pending", js.new_instance("Set", &[ids])?),
        ])?;
        state.entry.replace(entry.clone());
        js.call(&self.queue, "add", &[entry])?;
        Ok(js.null())
    }

    fn stage_exporters(self: &Rc<Self>, entry: J::Value, captured: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = Stage {
            event: js.get(&entry, "event")?,
            entry,
            registration: RefCell::new(js.undefined()),
            failure: RefCell::new(js.undefined()),
        };
        let bus = Rc::clone(self);
        let input = js.record(&[
            ("exporters", js.get(&self.registrations(), "length")?),
            ("captured", captured),
        ])?;
        let result = self.with_policy("busStage", input, move |kind, index| {
            bus.stage_effect(&state, kind, index)
        })?;
        self.freeze(result)
    }

    fn stage_effect(self: &Rc<Self>, state: &Stage<J>, kind: &str, index: J::Value) -> JsResult<J> {
        let js = self.js;
        let registration = state.registration.borrow().clone();
        match kind {
            "stage" => self.stage_one(state, index),
            "recordFailure" => {
                let error = state.failure.borrow().clone();
                self.record_exporter_failure(&registration, &error, false)?;
                Ok(js.null())
            }
            "settle" => {
                let id = js.get(&js.get(&registration, "exporter")?, "id")?;
                js.call(&self.queue, "settle", &[state.entry.clone(), id])
            }
            "required" => Ok(js.boolean(self.is(&js.get(&registration, "requirement")?, "required"))),
            "prune" => {
                self.remove_entry(state.entry.clone(), false)?;
                Ok(js.null())
            }
            "settled" => {
                let pending = js.call(&self.queue, "pending", std::slice::from_ref(&state.entry))?;
                Ok(js.boolean(js.equal(&js.get(&pending, "length")?, &js.number(0.0))))
            }
            "criticalRejected" => {
                self.reject_critical(&state.event)?;
                Ok(js.null())
            }
            "notify" => {
                self.notify_health();
                Ok(js.null())
            }
            "eventId" => js.get(&state.event, "eventId"),
            _ => Err(self.invalid_effect(kind)),
        }
    }

    fn stage_one(&self, state: &Stage<J>, index: J::Value) -> JsResult<J> {
        let js = self.js;
        let registration = self.indexed(&self.registrations(), index)?;
        state.registration.replace(registration.clone());
        let stage = js.get(&js.get(&registration, "exporter")?, "stage")?;
        if js.is_undefined(&stage) {
            return Ok(js.boolean(true));
        }
        let invoke = || {
            let exporter = js.get(&registration, "exporter")?;
            let pending = js.call(&stage, "call", &[exporter, state.event.clone()])?;
            if !js.is_undefined(&pending) {
                let promise = js.call(&js.global_value("Promise")?, "resolve", &[pending])?;
                js.call(&promise, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
            }
            Ok(())
        };
        match invoke() {
            Ok(()) => Ok(js.boolean(true)),
            Err(error) => {
                state.failure.replace(js.caught(error)?);
                Ok(js.boolean(false))
            }
        }
    }

    fn reject_critical(&self, event: &J::Value) -> JsResult<J, ()> {
        if self.is(&self.js.get(event, "priority")?, "critical") {
            self.increment("criticalRejected")?;
        }
        Ok(())
    }

    pub(super) fn remove_entry(&self, entry: J::Value, exported: bool) -> JsResult<J, ()> {
        let js = self.js;
        let removed = js.call(&self.queue, "delete", &[entry])?;
        if js.truthy(&removed) && exported {
            self.increment("exported")?;
        }
        Ok(())
    }
}
