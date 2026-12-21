//! The collaboration task board instance: Rust owns the board state and serializes changes; the
//! instance keeps the latest frozen snapshot and the tail of the change chain.

use super::super::super::{Js, JsResult, callback::callback_with};
use super::hook;

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let this = js.get(args, "1")?;
    let at = |index: &str| js.get(args, index);
    match action {
        "init" => init(js, hooks, &this, [at("2")?, at("3")?]),
        "snapshot" => js.get(&this, "snapshotValue"),
        "list" => {
            let filter = at("2")?;
            let filter = if js.nullish(&filter) { js.null() } else { filter };
            hook(
                js,
                hooks,
                "boardCommand",
                &[js.get(&this, "state")?, js.string("list"), filter],
            )
        }
        "create" | "update" => change(js, hooks, &this, (action == "create", [at("2")?, at("3")?, at("4")?])),
        _ => Err(js.error("TypeError", "Unknown team board command")),
    }
}

/// Fresh Rust board state configured from the options, an empty frozen snapshot and a settled tail.
fn init<J: Js>(js: J, hooks: &J::Value, this: &J::Value, [options, host]: [J::Value; 2]) -> JsResult<J> {
    let runtime = hook(js, hooks, "requireTeamRuntime", &[])?;
    let state = js.construct(&js.get(&runtime, "TeamBoardState")?, &[])?;
    let empty = js.record(&[("tasks", js.array(&[])?)])?;
    let snapshot = hook(js, hooks, "deepFreeze", &[empty])?;
    let tail = js.call(&js.global_value("Promise")?, "resolve", &[])?;
    for (key, value) in [
        ("host", host),
        ("state", state.clone()),
        ("snapshotValue", snapshot),
        ("tail", tail),
    ] {
        js.set(this, key, &value)?;
    }
    hook(js, hooks, "configureBoard", &[state, options])?;
    Ok(js.undefined())
}

/// One create or update: queued behind the previous change, bounded by the team and caller signals.
fn change<J: Js>(
    js: J,
    hooks: &J::Value,
    this: &J::Value,
    (create, [actor, input, signal]): (bool, [J::Value; 3]),
) -> JsResult<J> {
    let host = js.get(this, "host")?;
    let operation = hook(js, hooks, "combineSignals", &[js.get(&host, "signal")?, signal])?;
    let previous = js.get(this, "tail")?;
    let request = js.record(&[
        ("actor", actor.clone()),
        ("input", js.global_call("structuredClone", &[input])?),
        ("create", js.boolean(create)),
        ("lead", js.get(&host, "lead")?),
    ])?;
    let replace = callback_with(js, this, |js, this, args| {
        let before = js.get(&this, "snapshotValue")?;
        js.set(
            &this,
            "snapshotValue",
            &args.first().cloned().unwrap_or_else(|| js.undefined()),
        )?;
        Ok(before)
    })?;
    let callbacks = hook(
        js,
        hooks,
        "boardCallbacks",
        &[host, actor, operation.clone(), previous, replace],
    )?;
    let pending = hook(
        js,
        hooks,
        "boardChange",
        &[js.get(this, "state")?, request, callbacks, operation.clone()],
    )?;
    let settled = js.call(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
    js.set(this, "tail", &settled)?;
    hook(js, hooks, "abortable", &[pending, operation])
}
