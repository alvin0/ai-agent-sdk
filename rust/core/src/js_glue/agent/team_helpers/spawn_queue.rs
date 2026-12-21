//! The managed spawn backlog: Rust orders the FIFO and cancellation; the instance keeps the live
//! prepared entries, starts them when capacity frees and cancels each at most once.

use super::super::super::{Js, JsResult, callback::callback_with};
use super::{hook, policy_with};

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let this = js.get(args, "1")?;
    let at = |index: &str| js.get(args, index);
    match action {
        "init" => {
            let runtime = hook(js, hooks, "requireTeamRuntime", &[])?;
            let order = js.construct(&js.get(&runtime, "ManagedSpawnOrder")?, &[])?;
            let entries = js.construct(&js.global_value("Map")?, &[])?;
            for (key, value) in [
                ("signal", at("2")?),
                ("free", at("3")?),
                ("entries", entries),
                ("order", order),
            ] {
                js.set(&this, key, &value)?;
            }
            Ok(js.undefined())
        }
        "size" => js.get(&js.get(&this, "entries")?, "size"),
        "drain" => {
            let step = callback_with(js, &this, |js, this, args| {
                let arg = |index: usize| args.get(index).cloned().unwrap_or_else(|| js.undefined());
                drain_step(js, &this, (&js.text(&arg(0)).unwrap_or_default(), arg(1)))
            })?;
            policy_with(js, hooks, ("teamDrainQueue", js.null()), step)
        }
        "enqueue" => enqueue(js, &this, [at("2")?, at("3")?, at("4")?, at("5")?]),
        _ => Err(js.error("TypeError", "Unknown team queue command")),
    }
}

/// One drain decision: whether the queue is open, the next admitted slot, or starting that slot.
fn drain_step<J: Js>(js: J, this: &J::Value, (kind, id): (&str, J::Value)) -> JsResult<J> {
    let entries = js.get(this, "entries")?;
    match kind {
        "open" => {
            let aborted = js.truthy(&js.get(&js.get(this, "signal")?, "aborted")?);
            let size = js.numeric(&js.get(&entries, "size")?).unwrap_or_default();
            Ok(js.boolean(!aborted && size > 0.0))
        }
        "shift" => {
            let free = js.invoke(&js.get(this, "free")?, this, &[])?;
            js.call(&js.get(this, "order")?, "shift", &[free])
        }
        _ => {
            let entry = js.call(&entries, "get", std::slice::from_ref(&id))?;
            js.call(&entries, "delete", &[id])?;
            js.set(&js.get(&entry, "prepared")?, "queued", &js.boolean(false))?;
            js.call(&entry, "start", &[])?;
            Ok(js.undefined())
        }
    }
}

/// Queue one prepared spawn; any of its three signals cancels it while it still waits.
fn enqueue<J: Js>(js: J, this: &J::Value, [prepared, signal, start, cancelled]: [J::Value; 4]) -> JsResult<J> {
    let controller = js.get(&js.get(&prepared, "controller")?, "signal")?;
    let signals = js.array(&[signal, js.get(this, "signal")?, controller])?;
    let id = js.call(&js.get(this, "order")?, "enqueue", &[])?;
    let state = js.record(&[
        ("queue", this.clone()),
        ("id", id.clone()),
        ("signals", signals.clone()),
        ("cancelled", cancelled),
    ])?;
    let cancel = callback_with(js, &state, |js, state, _| cancel(js, &state))?;
    js.set(&state, "cancel", &cancel)?;
    let begin = js.record(&[("state", state), ("start", start)])?;
    let begin = callback_with(js, &begin, |js, begin, _| {
        cleanup(js, &js.get(&begin, "state")?)?;
        js.invoke(&js.get(&begin, "start")?, &js.undefined(), &[])
    })?;
    let entry = js.record(&[("prepared", prepared), ("start", begin)])?;
    js.call(&js.get(this, "entries")?, "set", &[id, entry])?;
    let signals = js.elements(&signals)?;
    for signal in &signals {
        js.listen(signal, &cancel)?;
    }
    let mut aborted = false;
    for signal in &signals {
        aborted = aborted || js.truthy(&js.get(signal, "aborted")?);
    }
    if aborted {
        js.invoke(&cancel, &js.undefined(), &[])?;
    }
    Ok(js.undefined())
}

fn cancel<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let queue = js.get(state, "queue")?;
    let id = js.get(state, "id")?;
    if !js.truthy(&js.call(&js.get(&queue, "order")?, "cancel", std::slice::from_ref(&id))?) {
        return Ok(js.undefined());
    }
    js.call(&js.get(&queue, "entries")?, "delete", &[id])?;
    cleanup(js, state)?;
    js.invoke(&js.get(state, "cancelled")?, &js.undefined(), &[])?;
    Ok(js.undefined())
}

fn cleanup<J: Js>(js: J, state: &J::Value) -> JsResult<J, ()> {
    let cancel = js.get(state, "cancel")?;
    for signal in js.elements(&js.get(state, "signals")?)? {
        js.unlisten(&signal, &cancel)?;
    }
    Ok(())
}
