//! The callbacks of a closed wave run on like a plain chain of functions. Nobody reads the answer
//! of the first one, but each callback still gets the answer of the one behind it.
use super::*;

/// Give each callback that waits an answer, now or as soon as the callback behind it ends.
pub(super) fn leave<J: Js>(js: J, owner: &J::Value) -> JsResult<J, ()> {
    let waiting = js.get_static(owner, "waiting")?;
    let rows = js.call_static(&live(js, "Array")?, "from", &[waiting])?;
    for row in js.elements(&rows)? {
        let [request, waiter] = js.read_slots(&row, ["0", "1"])?;
        let [inner, outcome] = js.read_slots(&waiter, ["inner", "outcome"])?;
        if !js.is_undefined(&outcome) {
            settle(js, owner, &request, &outcome)?;
        } else if js.is_undefined(&inner) {
            go_on(js, owner, request, &waiter)?;
        }
    }
    Ok(())
}

pub(super) fn outcome<J: Js>(js: J, failed: bool, value: J::Value) -> JsResult<J> {
    js.record_static(&[("failed", js.boolean(failed)), ("value", value)])
}

/// The callback that `request` waits for starts.
pub(super) fn begin<J: Js>(js: J, owner: &J::Value, request: J::Value) -> JsResult<J, ()> {
    let waiter = js.call_static(&js.get_static(owner, "waiting")?, "get", &[request])?;
    if js.is_undefined(&waiter) {
        return Ok(());
    }
    js.set_static(&waiter, "inner", &js.boolean(true))
}

/// The callback that `request` waits for has ended.
pub(super) fn settle<J: Js>(js: J, owner: &J::Value, request: &J::Value, outcome: &J::Value) -> JsResult<J, ()> {
    let waiting = js.get_static(owner, "waiting")?;
    let waiter = js.call_static(&waiting, "get", std::slice::from_ref(request))?;
    if js.is_undefined(&waiter) {
        return Ok(());
    }
    js.call_static(&waiting, "delete", std::slice::from_ref(request))?;
    let [failed, value] = js.read_slots(outcome, ["failed", "value"])?;
    let method = if js.truthy(&failed) { "reject" } else { "resolve" };
    js.call_static(&waiter, method, &[value]).map(drop)
}

/// Call the callback behind the one that waits. The end of the chain allows the call.
pub(super) fn go_on<J: Js>(js: J, owner: &J::Value, request: J::Value, waiter: &J::Value) -> JsResult<J, ()> {
    let policies = js.elements(&js.get_object_static(owner, "policies")?)?;
    let [effect, updated] = js.read_slots(waiter, ["effect", "updated"])?;
    let [policy, epoch, review, mut call] = js.read_slots(&effect, ["policy", "epoch", "review", "call"])?;
    if !js.is_undefined(&updated) {
        let cap = js.get_static(owner, "cap")?;
        call = js
            .call_static(&cap, "context", std::slice::from_ref(&updated))
            .unwrap_or(call);
    }
    for (index, callback) in policies.iter().enumerate() {
        let index = js.number(f64::from(u32::try_from(index).unwrap_or(u32::MAX)));
        let behind = js.numeric(&index) > js.numeric(&policy);
        if !behind || js.nullish(&js.get_static(callback, "before")?) {
            continue;
        }
        let next = js.record_static(&[
            ("policy", index),
            ("epoch", epoch),
            ("request", request),
            ("review", review),
            ("args", updated),
            ("call", call),
        ])?;
        return invocation::start(js, owner, &next).map(drop);
    }
    let allowed = outcome(js, false, named(js, "allow")?)?;
    settle(js, owner, &request, &allowed)
}
