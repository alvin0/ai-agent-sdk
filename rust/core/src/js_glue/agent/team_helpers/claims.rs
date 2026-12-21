//! Result claims: which recipient received which worker outcome. Outcome identity is numbered on
//! first sight; the receipt state is created on the first claim and answers JSON commands.

use super::super::super::{
    Js, JsResult,
    callback::{bind_callback, callback_with},
};
use super::hook;

/// A claims object with `recipients`/`delivered` sizes and claim, query and forget methods.
pub(super) fn create<J: Js>(js: J, hooks: J::Value) -> JsResult<J> {
    let identities = js.new_instance("WeakMap", &[])?;
    let state = js.record(&[("hooks", hooks), ("identities", identities), ("next", js.number(0.0))])?;
    let claims = js.object()?;
    for op in ["claim", "isClaimed", "release"] {
        let method = callback_with(js, &state, move |js, state, args| {
            let at = |index: usize| args.get(index).cloned().unwrap_or_else(|| js.undefined());
            outcome_command(js, &state, op, [at(0), at(1), at(2)])
        })?;
        js.set(&claims, op, &method)?;
    }
    for (op, field) in [("forgetRecipient", "recipient"), ("forgetWorker", "worker")] {
        let method = bind_callback(js, &state, move |[state, value, _]| {
            apply(js, &state, op, vec![(field, value)])
        })?;
        js.set(&claims, op, &method)?;
    }
    js.set(
        &claims,
        "clear",
        &bind_callback(js, &state, move |[state, _, _]| apply(js, &state, "clear", vec![]))?,
    )?;
    let size = bind_callback(js, &state, move |[state, _, _]| {
        let size = if js.is_undefined(&js.get(&state, "receipts")?) {
            js.number(0.0)
        } else {
            apply(js, &state, "recipientCount", vec![])?
        };
        js.record(&[("size", size)])
    })?;
    let accessor = js.record(&[
        ("get", size),
        ("enumerable", js.boolean(true)),
        ("configurable", js.boolean(true)),
    ])?;
    let object = js.global_value("Object")?;
    for key in ["recipients", "delivered"] {
        js.call(
            &object,
            "defineProperty",
            &[claims.clone(), js.string(key), accessor.clone()],
        )?;
    }
    Ok(claims)
}

/// Claims number an unseen outcome and create the receipt state; queries need both to exist.
fn outcome_command<J: Js>(
    js: J,
    state: &J::Value,
    op: &str,
    [recipient, worker, outcome]: [J::Value; 3],
) -> JsResult<J> {
    let identities = js.get(state, "identities")?;
    let mut id = js.call(&identities, "get", std::slice::from_ref(&outcome))?;
    if op == "claim" {
        if js.is_undefined(&id) {
            id = js.number(js.numeric(&js.get(state, "next")?).unwrap_or_default() + 1.0);
            js.set(state, "next", &id)?;
            js.call(&identities, "set", &[outcome, id.clone()])?;
        }
        if js.is_undefined(&js.get(state, "receipts")?) {
            let runtime = hook(js, &js.get(state, "hooks")?, "requireTeamRuntime", &[])?;
            let receipts = js.construct(&js.get(&runtime, "TeamReceiptState")?, &[])?;
            js.set(state, "receipts", &receipts)?;
        }
    } else if js.is_undefined(&js.get(state, "receipts")?) {
        return Ok(js.boolean(false));
    }
    apply(
        js,
        state,
        op,
        vec![("recipient", recipient), ("worker", worker), ("id", id)],
    )
}

/// `state?.apply(JSON.stringify({ op, ...fields }))`, parsed; `undefined` before the first claim.
fn apply<J: Js>(js: J, state: &J::Value, op: &str, fields: Vec<(&str, J::Value)>) -> JsResult<J> {
    let receipts = js.get(state, "receipts")?;
    if js.is_undefined(&receipts) {
        return Ok(js.undefined());
    }
    let mut entries = vec![("op", js.string(op))];
    entries.extend(fields);
    let reply = js.call(&receipts, "apply", &[js.stringify(js.record(&entries)?)?])?;
    if js.is_undefined(&reply) {
        Ok(reply)
    } else {
        js.parse(reply)
    }
}
