use super::{Js, JsResult, callback, leaf_effect as effect, promise};
use crate::leaf::retry::{number_fact, read_number};
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get(args, "0")?).unwrap_or_default();
    let now = js.get(args, "1")?;
    match action.as_str() {
        "backoff" => new_backoff(js, now),
        "pacing" => pacing(js, now),
        "drain" => drain(js, now, js.get(args, "2")?),
        _ => Err(js.error("TypeError", "Unknown background drain operation")),
    }
}

fn clock<J: Js>(js: J, now: &J::Value, receiver: &J::Value) -> JsResult<J, Value> {
    Ok(js
        .numeric(&js.invoke(now, receiver, &[])?)
        .map_or(Value::Null, number_fact))
}

fn new_backoff<J: Js>(js: J, now: J::Value) -> JsResult<J> {
    let state = Rc::new(std::cell::RefCell::new(json!({"failures": 0, "resumeAt": 0})));
    callback::callback_with(js, &now, move |js, now, args| {
        let action = args.first().and_then(|a| js.text(a)).unwrap_or_default();
        if action == "failures" {
            return effect::decode(js, state.borrow().get("failures").unwrap_or(&Value::Null));
        }
        let input = json!({"action": action, "state": state.borrow().clone()});
        let result = effect::leaf(js, "drainBackoff", &input, |_, _| clock(js, &now, &js.undefined()))?;
        match action.as_str() {
            "fail" | "succeed" => {
                state.replace(result);
                Ok(js.undefined())
            }
            "resumesAt" if result.is_null() => Ok(js.undefined()),
            _ => effect::decode(js, &result),
        }
    })
}

fn pacing<J: Js>(js: J, now: J::Value) -> JsResult<J> {
    let states = js.new_instance("Map", &[])?;
    let data = js.record_static(&[("now", now), ("states", states)])?;
    callback::callback_with(js, &data, |js, data, args| {
        let [states, now] = js.read_slots(&data, ["states", "now"])?;
        let mut args = args.iter().cloned();
        let action = args.next().and_then(|a| js.text(&a)).unwrap_or_default();
        let key = args.next().unwrap_or_else(|| js.undefined());
        let has_work = args.next().unwrap_or_else(|| js.undefined());
        let stored = |key: &J::Value| js.call_static(&states, "get", std::slice::from_ref(key));
        match action.as_str() {
            "failing" => js.call_static(&states, "has", &[key]),
            "delivered" => js.call_static(&states, "delete", &[key]),
            "failed" => failed(js, &states, &now, &key),
            "earliestResume" => earliest(js, key, has_work, stored),
            _ => pacing_status(js, &action, stored(&key)?),
        }
    })
}

fn failed<J: Js>(js: J, states: &J::Value, now: &J::Value, keys: &J::Value) -> JsResult<J> {
    super::iterable::for_each(js, keys, |key| {
        let mut state = js.call_static(states, "get", std::slice::from_ref(&key))?;
        if js.is_undefined(&state) {
            state = new_backoff(js, now.clone())?;
            js.call_static(states, "set", &[key, state.clone()])?;
        }
        js.invoke(&state, &js.undefined(), &[js.string("fail")])?;
        Ok(())
    })?;
    Ok(js.undefined())
}

fn pacing_status<J: Js>(js: J, action: &str, state: J::Value) -> JsResult<J> {
    let read = |name| {
        if js.is_undefined(&state) {
            Ok(js.undefined())
        } else {
            js.invoke(&state, &js.undefined(), &[js.string(name)])
        }
    };
    if action == "paused" {
        return Ok(js.boolean(js.truthy(&read("paused")?)));
    }
    let operation = if action == "down" {
        "drainDown"
    } else {
        "drainTentative"
    };
    let result = effect::leaf(js, operation, &effect::encode(js, read("failures")?)?, |_, _| {
        Ok(Value::Null)
    })?;
    effect::decode(js, &result)
}

fn earliest<J: Js>(
    js: J,
    keys: J::Value,
    has_work: J::Value,
    stored: impl Fn(&J::Value) -> JsResult<J>,
) -> JsResult<J> {
    let symbol = js.get_static(&js.global_value("Symbol")?, "iterator")?;
    let method = js.call_static(&js.global_value("Reflect")?, "get", &[keys.clone(), symbol])?;
    let iterator = js.invoke(&method, &keys, &[])?;
    let mut key = js.undefined();
    let result = effect::leaf(js, "drainEarliest", &Value::Null, |kind, _| match kind {
        "next" => {
            let next = js.call_static(&iterator, "next", &[])?;
            key = js.get_static(&next, "value")?;
            Ok(json!(!js.truthy(&js.get_static(&next, "done")?)))
        }
        "resumesAt" => {
            let state = stored(&key)?;
            if js.is_undefined(&state) {
                return Ok(Value::Null);
            }
            effect::encode(js, js.invoke(&state, &js.undefined(), &[js.string("resumesAt")])?)
        }
        _ => Ok(json!(js.equal(
            &js.invoke(&has_work, &js.undefined(), std::slice::from_ref(&key))?,
            &js.boolean(true)
        ))),
    })?;
    if result.is_null() {
        Ok(js.undefined())
    } else {
        effect::decode(js, &result)
    }
}

fn drain<J: Js>(js: J, now: J::Value, host: J::Value) -> JsResult<J> {
    let state = js.record(&[
        ("host", host),
        ("now", now.clone()),
        ("backoff", new_backoff(js, now)?),
        ("queued", js.boolean(false)),
        ("force", js.boolean(false)),
        ("stopped", js.boolean(false)),
        ("timer", js.undefined()),
    ])?;
    callback::bind_callback(js, &state, move |[state, action, value]| {
        let drain = Drain { js, state };
        if js.text(&action).as_deref() == Some("stop") {
            drain.stop()?;
        } else {
            drain.request(js.equal(&js.get_static(&value, "force")?, &js.boolean(true)))?;
        }
        Ok(js.undefined())
    })
}

#[derive(Clone)]
struct Drain<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Drain<J> {
    fn request(&self, force: bool) -> JsResult<J, ()> {
        self.apply("drainRequest", &json!(force), || Ok(false)).map(|_| ())
    }

    fn stop(&self) -> JsResult<J, ()> {
        let js = self.js;
        self.set_bool("stopped", true)?;
        let timer = js.get_static(&self.state, "timer")?;
        if !js.is_undefined(&timer) {
            js.clear_timer(timer)?;
        }
        js.set(&self.state, "timer", &js.undefined())
    }

    fn step(self) -> JsResult<J> {
        let js = self.js;
        promise::promise(js, move |scope| async move {
            let mut targets = js.undefined();
            let facts = self.apply("drainStart", &Value::Null, || {
                targets = self.host("stepTargets", &[])?;
                Ok(!js.is_undefined(&targets))
            })?;
            if facts.is_null() {
                return Ok(js.undefined());
            }
            let yielded = Rc::new(Cell::new(false));
            let yielded_flag = Rc::clone(&yielded);
            let host = js.get_static(&self.state, "host")?;
            let yield_before = callback::bind_callback(js, &host, move |[host, _, _]| {
                let result = js.call_static(&host, "foregroundWaiting", &[])?;
                yielded_flag.set(js.equal(&result, &js.boolean(true)));
                Ok(result)
            })?;
            let result = super::callback::call_value(js, &scope, "observationDrainFlush", || {
                self.host("flush", &[targets, yield_before])
            })
            .await;
            let outcome = match result {
                Ok(value) => effect::encode(js, value)?,
                Err(error) => {
                    let _ = js.caught(error);
                    Value::Null
                }
            };
            let input = json!({"force": facts.get("force"), "yielded": yielded.get(), "outcome": outcome});
            self.apply("drainDone", &input, || Ok(false))?;
            Ok(js.undefined())
        })
    }

    fn host(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js
            .call_static(&self.js.get_static(&self.state, "host")?, name, args)
    }

    fn set_bool(&self, name: &str, value: bool) -> JsResult<J, ()> {
        self.js.set(&self.state, name, &self.js.boolean(value))
    }

    fn flag(&self, name: &'static str) -> JsResult<J, Value> {
        Ok(json!(self.js.truthy(&self.js.get_static(&self.state, name)?)))
    }

    fn backoff(&self, action: &str) -> JsResult<J, Value> {
        let js = self.js;
        effect::encode(
            js,
            js.invoke(
                &js.get_static(&self.state, "backoff")?,
                &js.undefined(),
                &[js.string(action)],
            )?,
        )
    }

    fn apply(&self, name: &str, input: &Value, mut targets: impl FnMut() -> JsResult<J, bool>) -> JsResult<J, Value> {
        effect::leaf(self.js, name, input, |kind, payload| {
            if kind == "targets" {
                return Ok(json!(targets()?));
            }
            self.effect(kind, payload)
        })
    }

    fn effect(&self, kind: &str, payload: Value) -> JsResult<J, Value> {
        let js = self.js;
        match kind {
            "queued" => self.flag("queued"),
            "stopped" => self.flag("stopped"),
            "upgrade" => self.set_bool("force", true).map(|()| Value::Null),
            "canDrain" => effect::encode(js, self.host("canDrain", &[])?),
            "hasBacklog" => effect::encode(js, self.host("hasBacklog", &[js.boolean(payload == true)])?),
            "enqueue" => self.enqueue(payload == true),
            "dequeue" => {
                let force = self.flag("force")?;
                self.set_bool("queued", false)?;
                self.set_bool("force", false)?;
                Ok(force)
            }
            "paused" | "resumesAt" | "succeed" | "fail" => self.backoff(kind),
            "request" => self.request(payload == true).map(|()| Value::Null),
            "wake" => self.apply("drainWake", &Value::Null, || Ok(false)),
            "pending" => Ok(json!(!js.is_undefined(&js.get_static(&self.state, "timer")?))),
            "exporterResumeAt" => {
                effect::encode(js, js.opt_call(&js.get_static(&self.state, "host")?, "resumeAt", &[])?)
            }
            "clock" => clock(js, &js.get_static(&self.state, "now")?, &self.state),
            "schedule" => self.schedule(read_number(&payload)).map(|()| Value::Null),
            _ => Err(js.error("Error", "Unknown background drain effect")),
        }
    }

    fn enqueue(&self, force: bool) -> JsResult<J, Value> {
        let js = self.js;
        self.set_bool("queued", true)?;
        self.set_bool("force", force)?;
        let task = callback::bind_callback(js, &self.state, move |[state, _, _]| Drain { js, state }.step())?;
        self.host("enqueue", &[task])?;
        Ok(Value::Null)
    }

    fn schedule(&self, delay: f64) -> JsResult<J, ()> {
        let js = self.js;
        let wake = callback::bind_callback(js, &self.state, move |[state, _, _]| {
            js.set(&state, "timer", &js.undefined())?;
            Drain { js, state }.request(true)?;
            Ok(js.undefined())
        })?;
        let timer = js.timer(delay, &wake)?;
        js.set(&self.state, "timer", &timer)?;
        js.opt_call(&timer, "unref", &[])?;
        Ok(())
    }
}
