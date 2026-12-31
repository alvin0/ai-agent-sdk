//! Collaboration board helpers: notices injected into member sessions when tasks change, and the
//! create/list/update board tools with their argument checks.

use super::super::super::{
    Js, JsResult,
    callback::{bind_callback, callback_with},
    promise::adopt,
};
use super::{hook, object, policy, policy_with};
use crate::team::{board_tools as rules, managed_catalog::Tool};

pub(super) fn notices<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let at = |index: &str| js.get(args, index);
    let this = at("1")?;
    match action {
        "init" => {
            let runtime = hook(js, hooks, "requireTeamRuntime", &[])?;
            js.set(
                &this,
                "state",
                &js.construct(&js.get(&runtime, "TeamBoardState")?, &[])?,
            )?;
            for (key, index) in [("team", "2"), ("lead", "3"), ("sessions", "4"), ("onWake", "5")] {
                js.set(&this, key, &at(index)?)?;
            }
            Ok(js.undefined())
        }
        "changed" => {
            let input = js.record(&[("before", at("2")?), ("after", at("3")?)])?;
            notice(js, hooks, this, ("changed", input))
        }
        "closed" => {
            let input = js.record(&[("name", at("2")?), ("board", at("3")?)])?;
            notice(js, hooks, this, ("closed", input))
        }
        _ => Err(js.error("TypeError", "Unknown collaboration notice command")),
    }
}

/// `runRustPolicy(state.notices.bind(state), operation, input, effect)`.
fn notice<J: Js>(js: J, hooks: &J::Value, this: J::Value, (operation, input): (&str, J::Value)) -> JsResult<J> {
    let state = js.get(&this, "state")?;
    let binding = js.call(&js.get(&state, "notices")?, "bind", &[state])?;
    let context = js.record(&[("hooks", hooks.clone()), ("this", this)])?;
    let effect = bind_callback(js, &context, move |[context, kind, raw]| {
        let this = js.get(&context, "this")?;
        match js.text(&kind).as_deref() {
            Some("roster") => roster(js, &this),
            Some("inject") => inject(js, &js.get(&context, "hooks")?, &this, &raw),
            _ => {
                if let Err(error) = wake(js, &this, raw) {
                    js.caught(error)?;
                }
                Ok(js.null())
            }
        }
    })?;
    hook(
        js,
        hooks,
        "runRustPolicy",
        &[binding, js.string(operation), input, effect],
    )?;
    Ok(js.undefined())
}

fn roster<J: Js>(js: J, this: &J::Value) -> JsResult<J> {
    let sessions = js.get(this, "sessions")?;
    let lead = js.get(this, "lead")?;
    let mut members = Vec::new();
    for member in js.elements(&js.call(&js.get(this, "team")?, "members", &[])?)? {
        let (name, status) = (js.get(&member, "name")?, js.get(&member, "status")?);
        let local = js.call(&sessions, "has", std::slice::from_ref(&name))?;
        members.push(js.record(&[("name", name), ("status", status), ("local", local)])?);
    }
    js.record(&[("lead", lead), ("members", js.array(&members)?)])
}

fn inject<J: Js>(js: J, hooks: &J::Value, this: &J::Value, raw: &J::Value) -> JsResult<J> {
    let (name, text) = (js.get(raw, "name")?, js.get(raw, "text")?);
    let session = js.call(&js.get(this, "sessions")?, "get", &[name])?;
    if js.is_undefined(&session) {
        return Ok(js.boolean(false));
    }
    let delivered = (|| {
        let source = js.record(&[
            ("kind", js.string(rules::NOTICE_SOURCE.0)),
            ("producer", js.string(rules::NOTICE_SOURCE.1)),
        ])?;
        let block = js.record(&[("type", js.string("text")), ("text", text)])?;
        let input = js.record(&[("source", source), ("content", js.array(&[block])?)])?;
        let message = hook(js, hooks, "createUserMessage", &[input])?;
        js.call(&session, "inject", &[message])
    })();
    match delivered {
        Ok(_) => Ok(js.boolean(true)),
        Err(error) => {
            js.caught(error)?;
            Ok(js.boolean(false))
        }
    }
}

fn wake<J: Js>(js: J, this: &J::Value, raw: J::Value) -> JsResult<J> {
    if rules::wake_after_injection(js.equal(&raw, &js.get(this, "lead")?)) {
        js.call(&js.get(this, "team")?, "wake", &[raw])?;
        js.call(this, "onWake", &[])?;
    }
    Ok(js.undefined())
}

/// The create, list and update tools for one sender; the lead receives the lead schemas.
pub(super) fn tools<J: Js>(js: J, hooks: &J::Value, [board, sender, lead]: [J::Value; 3]) -> JsResult<J> {
    let is_lead = js.boolean(js.equal(&sender, &lead));
    let schemas = policy(js, hooks, "teamBoardTools", is_lead)?;
    let state = js.record(&[("hooks", hooks.clone()), ("board", board), ("sender", sender)])?;
    let mut tools = Vec::new();
    for (index, tool) in rules::TASK_TOOLS.into_iter().enumerate() {
        let op = rules::operation(tool);
        let definition = js.object()?;
        js.spread(&definition, js.get(&schemas, &index.to_string())?)?;
        js.set(&definition, "budgetExempt", &js.boolean(tool.budget_exempt()))?;
        let parse = bind_callback(js, &state, move |[state, raw, _]| {
            parse(js, &js.get(&state, "hooks")?, op, raw)
        })?;
        js.set(&definition, "parse", &parse)?;
        js.set(&definition, "execute", &execute(js, &state, tool)?)?;
        js.set(
            &definition,
            "isConcurrencySafe",
            &js.function(move |_| Ok(js.boolean(tool.concurrent())))?,
        )?;
        tools.push(hook(js, hooks, "defineTool", &[definition])?);
    }
    js.array(&tools)
}

fn execute<J: Js>(js: J, state: &J::Value, tool: Tool) -> JsResult<J> {
    let op = rules::operation(tool);
    if tool == Tool::TaskList {
        return bind_callback(js, state, move |[state, args, _]| {
            let filter = js.object()?;
            js.spread(&filter, args)?;
            js.set(&filter, "compact", &js.boolean(rules::COMPACT_LIST))?;
            js.call(&js.get(&state, "board")?, op, &[filter])
        });
    }
    callback_with(js, state, move |js, state, args| {
        let at = |index: usize| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        let (args, context) = (at(0), at(1));
        adopt(js, || {
            let board = js.get(&state, "board")?;
            let sender = js.get(&state, "sender")?;
            js.call(&board, op, &[sender, args, js.get(&context, "signal")?])
        })
    })
}

/// Board tool arguments: an object whose keys, ids, status and action the policy checks.
fn parse<J: Js>(js: J, hooks: &J::Value, op: &str, raw: J::Value) -> JsResult<J> {
    let value = object(js, hooks, raw, js.string("task arguments"))?;
    let effect = bind_callback(js, &value, move |[value, key, _]| match js.text(&key).as_deref() {
        Some("keys") => js.call(&js.global_value("Object")?, "keys", &[value]),
        Some("validIds") => valid_ids(js, &value),
        Some("status") => {
            if js.is_undefined(&js.get(&value, "status")?) {
                return Ok(js.null());
            }
            js.global_call("String", &[js.get(&value, "status")?])
        }
        _ => {
            let action = js.get(&value, "action")?;
            Ok(if js.type_of(&action) == super::Type::String {
                js.get(&value, "action")?
            } else {
                js.null()
            })
        }
    })?;
    policy_with(js, hooks, ("teamBoardToolParse", js.string(op)), effect)?;
    Ok(value)
}

/// Keep the observable getter and Array.every calls of the public filter.
fn valid_ids<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    if js.is_undefined(&js.get(value, "ids")?) {
        return Ok(js.boolean(true));
    }
    if !js.is_array(&js.get(value, "ids")?)? {
        return Ok(js.boolean(false));
    }
    if !js
        .numeric(&js.get(&js.get(value, "ids")?, "length")?)
        .is_some_and(rules::valid_count)
    {
        return Ok(js.boolean(false));
    }
    let check = js.function(move |[id, _, _]| {
        let text = js.type_of(&id) == super::Type::String;
        Ok(js.boolean(rules::valid_id(if text { js.string_units(&id) } else { None })))
    })?;
    js.call(&js.get(value, "ids")?, "every", &[check])
}
