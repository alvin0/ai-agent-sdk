use super::{Js, JsResult, callback::bind_callback, session::freeze, sync_policy};
use crate::session::{PendingInput, SessionInputAdmission, SessionInputEvent};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

struct Input<J: Js> {
    js: J,
    state: J::Value,
    admission: Rc<RefCell<SessionInputAdmission>>,
}

pub(super) fn open<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let state = js.record(&[("host", js.get(args, "0")?), ("hooks", js.get(args, "1")?)])?;
    let admission = Rc::new(RefCell::new(SessionInputAdmission::default()));
    let input = js.object()?;
    for method in [
        "inject",
        "observeRoundBoundary",
        "drainInjections",
        "hasUnansweredInput",
        "lastOutcome",
        "snapshotHistory",
        "reset",
        "releaseRound",
        "bindBoundaries",
    ] {
        let admission = Rc::clone(&admission);
        let function = bind_callback(js, &state, move |[state, value, _]| {
            Input {
                js,
                state,
                admission: Rc::clone(&admission),
            }
            .dispatch(method, value)
        })?;
        js.set(&input, method, &function)?;
    }
    Ok(input)
}

impl<J: Js> Input<J> {
    fn dispatch(&self, method: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match method {
            "inject" => self.inject(value),
            "observeRoundBoundary" => self.observe(&value),
            "drainInjections" => self.drain(),
            "hasUnansweredInput" => {
                if self.admission.borrow().pending() != PendingInput::None {
                    return Ok(js.boolean(true));
                }
                let history = self.history()?;
                let owned = self.hook("hasOwnedTurnInput", std::slice::from_ref(&history))?;
                if !js.is_undefined(&owned) {
                    return Ok(owned);
                }
                self.hook("hasOutstandingInput", &[js.call_static(&history, "messages", &[])?])
            }
            "lastOutcome" => js.get_static(&self.state, "outcome"),
            "snapshotHistory" => self.snapshot(),
            "reset" => {
                js.set_static(&self.state, "pending", &js.undefined())?;
                js.set_static(&self.state, "outcome", &js.undefined())?;
                self.admission.borrow_mut().clear_queued();
                Ok(js.undefined())
            }
            "releaseRound" => {
                self.admission.borrow_mut().set_round(false);
                Ok(js.undefined())
            }
            _ => self.bind(),
        }
    }

    fn host(&self, method: &'static str) -> JsResult<J> {
        self.js
            .call_static(&self.js.get_static(&self.state, "host")?, method, &[])
    }

    fn hook(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(
            &js.get_static(&js.get_static(&self.state, "hooks")?, name)?,
            &js.undefined(),
            args,
        )
    }

    fn history(&self) -> JsResult<J> {
        self.host("history")
    }

    fn inject(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let history = self.history()?;
        let owned = self.hook("injectOwnedTurn", &[history.clone(), value.clone()])?;
        if !js.is_undefined(&owned) {
            return Ok(owned);
        }
        let message = self.hook("userMessage", &[value])?;
        let event = js.record(&[("kind", js.string("user")), ("message", message)])?;
        let running = js.equal(&self.host("isRunning")?, &js.boolean(true));
        let mut count = js.undefined();
        sync_policy::agent(js, "sessionInject", &json!({"running": running}), |effect, _| {
            match effect {
                "inFlight" => return Ok(json!(self.admission.borrow().in_flight())),
                "queue" => count = self.queue(&event)?,
                "drain" => {
                    self.drain()?;
                }
                _ => {
                    js.call_static(&history, "append", std::slice::from_ref(&event))?;
                    count = js.get_static(&js.call_static(&history, "entries", &[])?, "length")?;
                }
            }
            Ok(Value::Null)
        })?;
        Ok(count)
    }

    fn queue(&self, event: &J::Value) -> JsResult<J> {
        let js = self.js;
        let history = self.history()?;
        let class = js.get_static(&js.get_static(&self.state, "hooks")?, "History")?;
        // Validate the entire pending batch against the live retention policy first.
        let candidate = js.call_static(
            &class,
            "fromSnapshot",
            &[
                js.call_static(&history, "snapshot", &[])?,
                self.host("historyLimits")?,
                js.call_static(&history, "imageRetentionPolicy", &[])?,
            ],
        )?;
        let batch = self.pending_events(&js.get_static(&self.state, "pending")?)?;
        js.call_static(&batch, "push", &[js.record(&[("event", event.clone())])?])?;
        js.call_static(&candidate, "appendBatch", &[batch])?;
        let mut pending = js.get_static(&self.state, "pending")?;
        if js.is_undefined(&pending) {
            pending = js.construct(&class, &[self.pending_limits(&history)?])?;
            js.set_static(&self.state, "pending", &pending)?;
        }
        let entry = js.call_static(&pending, "append", std::slice::from_ref(event))?;
        let event = js.get_static(&entry, "event")?;
        let extending = if js.equal(&js.get_static(&event, "kind")?, &js.string("user")) {
            let message = js.get_static(&event, "message")?;
            let source = js.get_static(&message, "source")?;
            js.equal(&js.get_static(&source, "kind")?, &js.string("user"))
                || js.truthy(&self.hook("isManagedTeamNotice", &[js.get_static(&event, "message")?])?)
        } else {
            false
        };
        self.admission.borrow_mut().record_queued(extending);
        Ok(js.number(self.history_size(&self.history()?)? + self.history_size(&pending)?))
    }

    fn pending_limits(&self, history: &J::Value) -> JsResult<J> {
        let js = self.js;
        let limits = self.host("historyLimits")?;
        let retention = js.call_static(history, "imageRetentionPolicy", &[])?;
        if !js.equal(&js.opt_get_static(&retention, "persist")?, &js.string("drop-pruned")) {
            return Ok(limits);
        }
        let limits = if js.nullish(&limits) { js.object()? } else { limits };
        self.hook("preRetentionLimits", &[self.hook("resolveHistoryLimits", &[limits])?])
    }

    fn history_size(&self, history: &J::Value) -> JsResult<J, f64> {
        let js = self.js;
        let entries = js.call_static(history, "entries", &[])?;
        Ok(js.numeric(&js.get_static(&entries, "length")?).unwrap_or_default())
    }

    fn pending_events(&self, pending: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(pending) {
            return js.array(&[]);
        }
        let entries = js.call_static(pending, "entries", &[])?;
        let convert = js.function(move |[entry, _, _]| js.record(&[("event", js.get_static(&entry, "event")?)]))?;
        js.call_static(&entries, "map", &[convert])
    }

    fn drain(&self) -> JsResult<J> {
        let js = self.js;
        let pending = js.get_static(&self.state, "pending")?;
        if !js.is_undefined(&pending) {
            let history = self.history()?;
            js.call_static(&history, "appendBatch", &[self.pending_events(&pending)?])?;
            js.set_static(&self.state, "pending", &js.undefined())?;
            self.admission.borrow_mut().clear_queued();
        }
        Ok(js.undefined())
    }

    fn observe(&self, event: &J::Value) -> JsResult<J> {
        let js = self.js;
        let tag = js.get_static(event, "type")?;
        let tag = js.text(&tag);
        if matches!(tag.as_deref(), Some("text-delta" | "reasoning-delta" | "image-delta")) {
            return Ok(js.undefined());
        }
        let kind = if tag.as_deref() == Some("span-start") {
            js.text(&js.get_static(event, "kind")?)
        } else {
            None
        };
        sync_policy::agent(
            js,
            "sessionInputBoundary",
            &json!({"type": tag, "kind": kind}),
            |effect, _| {
                let observed = match effect {
                    "chat" => SessionInputEvent::ChatStarted,
                    "tool" => SessionInputEvent::ToolCalled,
                    "stepEnd" => SessionInputEvent::StepEnded,
                    "terminal" => SessionInputEvent::Terminal,
                    "inFlight" => return Ok(json!(self.admission.borrow().in_flight())),
                    "toolMessage" => return Ok(json!(tool_message(js, event)?)),
                    "outcome" => {
                        js.set_static(&self.state, "outcome", &js.get_static(event, "outcome")?)?;
                        return Ok(Value::Null);
                    }
                    _ => {
                        self.drain()?;
                        return Ok(Value::Null);
                    }
                };
                Ok(json!(self.admission.borrow_mut().observe(observed)))
            },
        )?;
        Ok(js.undefined())
    }

    fn snapshot(&self) -> JsResult<J> {
        let js = self.js;
        let owner = self.history()?;
        let history = js.call_static(&owner, "snapshot", &[])?;
        let history = self.hook("snapshotOwnedTurnInput", &[owner, history])?;
        let pending = js.get_static(&self.state, "pending")?;
        if js.is_undefined(&pending) {
            return Ok(history);
        }
        let pending = js.call_static(&pending, "entries", &[])?;
        if js.equal(&js.get_static(&pending, "length")?, &js.number(0.0)) {
            return Ok(history);
        }
        let entries = js.get_static(&history, "entries")?;
        let offset = js.numeric(&js.get_static(&entries, "length")?).unwrap_or_default();
        let renumber = js.function(move |[entry, index, _]| {
            let entry = sync_policy::overlay(js, entry)?;
            js.set_static(
                &entry,
                "seq",
                &js.number(offset + js.numeric(&index).unwrap_or_default() + 1.0),
            )?;
            freeze(js, entry)
        })?;
        let rest = js.call_static(&pending, "map", &[renumber])?;
        let entries = freeze(js, js.call_static(&entries, "concat", &[rest])?)?;
        freeze(js, js.record(&[("version", js.number(1.0)), ("entries", entries)])?)
    }

    fn bind(&self) -> JsResult<J> {
        let js = self.js;
        let admission = Rc::clone(&self.admission);
        let boundary = bind_callback(js, &self.state, move |[state, in_flight, _]| {
            let in_flight = js.truthy(&in_flight);
            admission.borrow_mut().set_round(in_flight);
            if !in_flight {
                Input {
                    js,
                    state,
                    admission: Rc::clone(&admission),
                }
                .drain()?;
            }
            Ok(js.undefined())
        })?;
        self.hook("bindModelRequestBoundary", &[self.history()?, boundary])?;
        let admission = Rc::clone(&self.admission);
        let deliver = bind_callback(js, &self.state, move |[state, _, _]| {
            let claimed = admission.borrow_mut().claim_extending();
            if claimed {
                Input {
                    js,
                    state,
                    admission: Rc::clone(&admission),
                }
                .drain()?;
            }
            Ok(js.boolean(claimed))
        })?;
        let admission = Rc::clone(&self.admission);
        let pending = js.function(move |_| Ok(js.boolean(admission.borrow().pending() == PendingInput::Extending)))?;
        self.hook("bindQueuedInput", &[self.history()?, deliver, pending])
    }
}

fn tool_message<J: Js>(js: J, event: &J::Value) -> JsResult<J, bool> {
    let message = js.get_static(event, "message")?;
    if js.nullish(&message) {
        return Ok(false);
    }
    let content = js.get_static(&message, "content")?;
    let predicate = js.function(move |[block, _, _]| {
        Ok(js.boolean(js.equal(&js.get_static(&block, "type")?, &js.string("tool-call"))))
    })?;
    Ok(js.equal(&js.call_static(&content, "some", &[predicate])?, &js.boolean(true)))
}
