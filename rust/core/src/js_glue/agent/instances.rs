//! Class instances whose glue constructor opens runtime state on `this.state`: `init` opens it and
//! exposes one field from it, and every other action runs against that state.

use super::{Js, JsResult};

fn as_text<J: Js>(js: J, value: &J::Value) -> JsResult<J, String> {
    Ok(js.text(value).unwrap_or_default())
}

type Inner<J> = fn(J, &<J as Js>::Value, <J as Js>::Value) -> JsResult<J>;

/// `ProgramRun`: `port` comes from the state; `fatal` reads and writes through it.
pub(super) fn program<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    match as_text(js, &js.get(args, "0")?)?.as_str() {
        "init" => open(js, args, hooks, (super::loop_tools::program_run, "port")),
        "fatal" => js.get(&state(js, args)?, "fatal"),
        "setFatal" => {
            js.set(&state(js, args)?, "fatal", &js.get(args, "2")?)?;
            Ok(js.undefined())
        }
        _ => forward(js, args, hooks, super::loop_tools::program_run),
    }
}

/// `ScheduledToolHost`: `call` comes from the state.
pub(super) fn slot<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    match as_text(js, &js.get(args, "0")?)?.as_str() {
        "init" => open(js, args, hooks, (super::loop_tools::scheduled_slot, "call")),
        _ => forward(js, args, hooks, super::loop_tools::scheduled_slot),
    }
}

fn state<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    js.get(&js.get(args, "1")?, "state")
}

/// `['init', this, ...params]` opens `['open', ...params]` and sets the exposed field, then `state`.
fn open<J: Js>(js: J, args: &J::Value, hooks: J::Value, (inner, exposed): (Inner<J>, &str)) -> JsResult<J> {
    let mut items = js.elements(args)?.into_iter();
    let (Some(_), Some(instance)) = (items.next(), items.next()) else {
        return Err(js.error("TypeError", "Missing instance"));
    };
    let opened: Vec<J::Value> = std::iter::once(js.string("open")).chain(items).collect();
    let state = inner(js, &js.array(&opened)?, hooks)?;
    js.set(&instance, exposed, &js.get(&state, exposed)?)?;
    js.set(&instance, "state", &state)?;
    Ok(js.undefined())
}

/// `[action, this, ...params]` runs as `[action, this.state, ...params]`.
fn forward<J: Js>(js: J, args: &J::Value, hooks: J::Value, inner: Inner<J>) -> JsResult<J> {
    let mut items = js.elements(args)?;
    let Some(instance) = items.get_mut(1) else {
        return Err(js.error("TypeError", "Missing instance"));
    };
    *instance = js.get(instance, "state")?;
    inner(js, &js.array(&items)?, hooks)
}
