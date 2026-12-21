//! Runtime team option capture: Rust validates the shape while member names, session options and
//! the event callbacks are captured here; member-name conflicts become identity errors.

use super::super::{Js, JsResult, callback::callback_with};
use super::hook;

/// `captureRuntimeTeamOptions(value)`.
pub(super) fn capture<J: Js>(js: J, hooks: &J::Value, value: J::Value) -> JsResult<J> {
    let on_event = js.function(move |[value, receiver, _]| bind(js, value, receiver, false))?;
    let on_agent_event = js.function(move |[value, receiver, _]| bind(js, value, receiver, true))?;
    let captures = js.record(&[
        ("memberName", js.get(hooks, "memberName")?),
        ("session", js.get(hooks, "captureRuntimeSessionOptions")?),
        ("onEvent", on_event),
        ("onAgentEvent", on_agent_event),
    ])?;
    let translate = callback_with(js, hooks, |js, hooks, args| {
        translate(js, &hooks, args.first().cloned().unwrap_or_else(|| js.undefined()))
    })?;
    let args = [js.string("teamOptions"), value, captures, js.undefined(), translate];
    hook(js, hooks, "compositionOptions", &args)
}

/// The captured callback, applied with its original receiver; `onEvent` returns nothing.
fn bind<J: Js>(js: J, value: J::Value, receiver: J::Value, forward: bool) -> JsResult<J> {
    let target = js.record(&[("value", value), ("receiver", receiver)])?;
    callback_with(js, &target, move |js, target, args| {
        let args = if forward {
            args.to_vec()
        } else {
            args.iter().take(1).cloned().collect()
        };
        let args = if args.is_empty() && !forward {
            vec![js.undefined()]
        } else {
            args
        };
        let reflect = js.global_value("Reflect")?;
        let applied = js.call(
            &reflect,
            "apply",
            &[
                js.get(&target, "value")?,
                js.get(&target, "receiver")?,
                js.array(&args)?,
            ],
        )?;
        Ok(if forward { applied } else { js.undefined() })
    })
}

fn translate<J: Js>(js: J, hooks: &J::Value, fault: J::Value) -> JsResult<J> {
    let code = js.get(&fault, "code")?;
    if js.equal(&code, &js.string("TEAM_MEMBER_CONFLICT")) {
        let args = [
            code,
            js.string("team-member-name"),
            js.get(&fault, "first")?,
            js.get(&fault, "index")?,
        ];
        return hook(js, hooks, "capabilityIdentityError", &args);
    }
    js.new_instance("TypeError", &[js.get(&fault, "message")?])
}
