use super::Port;
use crate::composition::observation_port::{self, Admission, Checkpoint};
use crate::js_glue::composition::capture_effects;
use crate::js_glue::{
    Js, JsResult,
    promise::{Scope, promise},
    session::freeze,
};
use serde_json::{Value, json};

struct Delivery<J: Js> {
    input: J::Value,
    admission: J::Value,
    signal: J::Value,
    terminal: bool,
}

struct Receipt<J: Js> {
    id: J::Value,
    result: Checkpoint,
    boundary: J::Value,
    delivery: Option<J::Value>,
    terminal: bool,
}

impl<J: Js> Port<J> {
    pub(super) fn open_span(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let backend = self.get("spanBackend")?;
        if !js.is_undefined(&backend) {
            let opened = (|| {
                let raw = js.invoke(&backend, &self.get("owner")?, std::slice::from_ref(&input))?;
                let span = self.hook("snapshotObservationSpan", &[raw])?;
                let matches_run = !js.is_undefined(&span)
                    && js.equal(
                        &js.get(&js.get(&span, "correlation")?, "runId")?,
                        &js.get(&input, "runId")?,
                    );
                Ok(matches_run.then_some(span))
            })();
            match opened {
                Ok(Some(span)) => return Ok(span),
                Ok(None) => {}
                Err(error) => {
                    js.caught(error)?;
                }
            }
            self.increment(&self.state, "processorFailures")?;
        }
        self.hook("createCoreSpan", &[input])
    }

    pub(super) fn capture(&self, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let admission = self.admit_event(event.clone())?;
        self.call("scheduler", "requestDrain", &[])?;
        let id = js.get(&event, "eventId")?;
        let result = self.checkpoint_action(&admission, false, true)?;
        self.receipt(Receipt {
            id,
            result,
            boundary: js.string("none"),
            delivery: None,
            terminal: false,
        })
    }

    pub(super) fn checkpoint(
        self,
        input: J::Value,
        signal: J::Value,
        (terminal, captured): (bool, Option<J::Value>),
    ) -> JsResult<J> {
        let js = self.js;
        promise(js, move |scope| async move {
            let admission = if let Some(admission) = captured {
                admission
            } else if terminal {
                self.call("owner", "admitTerminal", std::slice::from_ref(&input))?
            } else {
                self.admit_event(input.clone())?
            };
            let key = if terminal { "runId" } else { "eventId" };
            let mut id = if terminal { js.undefined() } else { js.get(&input, key)? };
            let operational = self.equals(&js.get(&self.get("owner")?, "mode")?, "operational");
            let action = self.checkpoint_action(&admission, terminal, operational)?;
            if matches!(action, Checkpoint::Deliver) {
                return self
                    .deliver_checkpoint(
                        Delivery {
                            input,
                            admission,
                            signal,
                            terminal,
                        },
                        &scope,
                    )
                    .await;
            }
            match action {
                Checkpoint::Rejected("exporter-unavailable") => id = js.get(&input, key)?,
                Checkpoint::Accepted => self.request_checkpoint_drain(terminal)?,
                Checkpoint::Closed if terminal => {}
                _ => self.request_checkpoint_drain(false)?,
            }
            if terminal {
                id = js.get(&input, key)?;
            }
            self.receipt(Receipt {
                id,
                result: action,
                boundary: js.string("none"),
                delivery: None,
                terminal,
            })
        })
    }

    async fn deliver_checkpoint(&self, delivery: Delivery<J>, scope: &Scope<J>) -> JsResult<J> {
        let Delivery {
            input,
            admission,
            signal,
            terminal,
        } = delivery;
        let js = self.js;
        let key = if terminal { "runId" } else { "eventId" };
        let (run, sequence) = if terminal {
            (js.get(&input, "runId")?, js.undefined())
        } else {
            let entry = js.get(&admission, "entry")?;
            (js.get(&entry, "runId")?, js.get(&entry, "sequence")?)
        };
        let pending = self.call("scheduler", "checkpointRun", &[run, sequence, self.deadline()?, signal])?;
        self.request_checkpoint_drain(terminal)?;
        let delivery = scope.wait_result(Ok(pending)).await?;
        let required = js.truthy(&js.get(&delivery, "requiredComplete")?);
        let reached = if required {
            js.get(&delivery, "reachedBoundary")?
        } else {
            js.string("none")
        };
        let result = observation_port::delivered(required, !self.equals(&reached, "none"), self.flag("sealed")?);
        let boundary = if matches!(result, Checkpoint::Accepted) {
            reached
        } else {
            js.string("none")
        };
        self.receipt(Receipt {
            id: js.get(&input, key)?,
            result,
            boundary,
            delivery: terminal.then_some(delivery),
            terminal,
        })
    }

    fn request_checkpoint_drain(&self, terminal: bool) -> JsResult<J, ()> {
        let js = self.js;
        let args = if terminal {
            vec![js.record(&[("force", js.boolean(true))])?]
        } else {
            Vec::new()
        };
        self.call("scheduler", "requestDrain", &args)?;
        Ok(())
    }

    fn checkpoint_action(&self, admission: &J::Value, terminal: bool, operational: bool) -> JsResult<J, Checkpoint> {
        let js = self.js;
        let status = js.text(&js.get(admission, "status")?).unwrap_or_default();
        let reason = js.text(&js.get(admission, "reason")?).unwrap_or_default();
        let has_entry = !js.is_undefined(&js.get(admission, "entry")?);
        Ok(observation_port::checkpoint(
            terminal,
            operational,
            Admission {
                status: &status,
                reason: &reason,
                has_entry,
            },
        ))
    }

    fn receipt(&self, model: Receipt<J>) -> JsResult<J> {
        let Receipt {
            id,
            result,
            boundary,
            delivery,
            terminal,
        } = model;
        let js = self.js;
        let outcome = result
            .receipt(terminal, !self.equals(&boundary, "none"))
            .ok_or_else(|| js.error("Error", "Observation checkpoint is pending"))?;
        let receipt = js.record(&[
            (if terminal { "runId" } else { "eventId" }, id),
            ("status", js.string(outcome.status)),
            ("durable", js.boolean(outcome.durable)),
            ("boundary", boundary),
        ])?;
        if let Some(reason) = outcome.reason {
            js.define(&receipt, "reason", &js.string(reason))?;
        }
        if let Some(delivery) = delivery {
            js.define(&receipt, "delivery", &delivery)?;
        }
        freeze(js, receipt)
    }

    fn admit_event(&self, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let current = match self.process_event(event) {
            Ok(Some(event)) => event,
            other => {
                if let Err(error) = other {
                    js.caught(error)?;
                }
                self.increment(&self.state, "processorFailures")?;
                return freeze(
                    js,
                    js.record(&[
                        ("status", js.string("rejected")),
                        ("reason", js.string("processor-failed")),
                    ])?,
                );
            }
        };
        let admission = self.call("store", "admitEvent", &[current])?;
        if self.equals(&js.get(&admission, "status")?, "accepted") {
            let entry = js.get(&admission, "entry")?;
            if self.equals(&js.opt_get(&entry, "kind")?, "event") {
                self.call("ring", "record", &[js.get(&entry, "item")?])?;
            }
        }
        Ok(admission)
    }

    fn process_event(&self, event: J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let privacy = self.privacy()?;
        let processors = js.elements(&self.get("processors")?)?;
        let mut current = event;
        let processed = capture_effects(
            js,
            |host| observation_port::process_event(processors.len(), host),
            |effect, input| {
                if effect == "sanitize" {
                    current = self.sanitize_initial(&current, &privacy, input == true)?;
                    return Ok(Value::Null);
                }
                let processor = input
                    .as_u64()
                    .and_then(|index| usize::try_from(index).ok())
                    .and_then(|index| processors.get(index))
                    .ok_or_else(|| js.error("Error", "Unknown observation processor"))?;
                let next = js.call(processor, "transform", &[current.clone()])?;
                if js.is_undefined(&next) {
                    return Ok(json!(false));
                }
                let safe = self.hook("sanitizeObservationEvent", &[next, privacy.clone()])?;
                let same = self.same_envelope(&current, &safe)?;
                if same {
                    current = safe;
                }
                Ok(json!(same))
            },
        )?;
        Ok((processed == true).then_some(current))
    }

    fn sanitize_initial(&self, event: &J::Value, privacy: &J::Value, for_delivery: bool) -> JsResult<J> {
        let name = if for_delivery {
            "sanitizeForDelivery"
        } else {
            "sanitizeObservationEvent"
        };
        self.hook(name, &[event.clone(), privacy.clone()])
    }

    fn same_envelope(&self, left: &J::Value, right: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        for key in [
            "eventId",
            "sequence",
            "name",
            "phase",
            "occurredAt",
            "monotonicMs",
            "priority",
        ] {
            if !js.equal(&js.get(left, key)?, &js.get(right, key)?) {
                return Ok(false);
            }
        }
        for key in ["resource", "correlation"] {
            if !js.equal(&js.stringify(js.get(left, key)?)?, &js.stringify(js.get(right, key)?)?) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
