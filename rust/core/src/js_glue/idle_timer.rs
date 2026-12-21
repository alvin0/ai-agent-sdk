use super::{Js, JsResult, callback, leaf_effect};
use crate::leaf::retry::{number_fact, read_number};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let receiver = js.get_static(args, "3")?;
    let state = js.record_static(&[
        ("timeout", js.get_static(args, "0")?),
        ("onIdle", js.get_static(args, "1")?),
        ("now", js.get_static(args, "2")?),
        ("receiver", receiver),
        ("timer", js.undefined()),
    ])?;
    let policy = Rc::new(RefCell::new(json!({})));
    let fire = Rc::clone(&policy);
    let fire = callback::bind_callback(js, &state, move |[state, _, _]| {
        js.set_static(&state, "timer", &js.undefined())?;
        apply(js, &state, &fire, "fire")
    })?;
    js.set_static(&state, "fire", &fire)?;
    callback::bind_callback(js, &state, move |[state, action, _]| {
        apply(js, &state, &policy, &js.text(&action).unwrap_or_default())
    })
}

fn apply<J: Js>(js: J, state: &J::Value, policy: &RefCell<Value>, action: &str) -> JsResult<J> {
    let timeout = js
        .numeric(&js.get_static(state, "timeout")?)
        .map_or(Value::Null, number_fact);
    let pending = !js.is_undefined(&js.get_static(state, "timer")?);
    let input = json!({ "action": action, "state": policy.borrow().clone(), "pending": pending, "timeout": timeout });
    let result = leaf_effect::leaf(js, "idleTimer", &input, |_, _| now(js, state))?;
    policy.replace(result.get("state").cloned().unwrap_or(Value::Null));
    if result.get("clear") == Some(&Value::Bool(true)) {
        let timer = js.get_static(state, "timer")?;
        if !js.is_undefined(&timer) {
            js.clear_timer(timer)?;
            js.set_static(state, "timer", &js.undefined())?;
        }
    }
    if let Some(delay) = result.get("delay").filter(|delay| !delay.is_null()) {
        let timer = js.timer(read_number(delay), &js.get_static(state, "fire")?)?;
        js.set_static(state, "timer", &timer)?;
    }
    if result.get("notify") == Some(&Value::Bool(true)) {
        callback::call_sync(js, "onIdle", || {
            let receiver = js.get_static(state, "receiver")?;
            js.invoke(&js.get_static(state, "onIdle")?, &receiver, &[])
        })?;
    }
    Ok(js.undefined())
}

fn now<J: Js>(js: J, state: &J::Value) -> JsResult<J, Value> {
    let now = js.get_static(state, "now")?;
    let result = if js.is_undefined(&now) {
        js.call_static(&js.global_value("performance")?, "now", &[])?
    } else {
        js.invoke(&now, &js.get_static(state, "receiver")?, &[])?
    };
    Ok(js.numeric(&result).map_or(Value::Null, number_fact))
}
