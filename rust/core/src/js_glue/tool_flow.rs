//! Live tool effects. Entry functions never retain a host value. Each invocation
//! supplies its own context so nested and detached callbacks cannot cross runs.
use super::{Js, JsResult, Type, callback::bind_shared};
mod admission;
mod approval;
mod attachment;
mod authority;
mod deadline;
mod detached;
mod invocation;
mod program;

use std::sync::LazyLock;

static CONTRACT: LazyLock<serde_json::Value> = LazyLock::new(crate::tool::host::contract);

fn label(path: &str) -> &'static str {
    CONTRACT
        .pointer(path)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
}

fn flag(path: &str) -> bool {
    CONTRACT
        .pointer(path)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or_default()
}

fn missing(key: &str) -> &'static str {
    CONTRACT
        .get("missing")
        .and_then(|s| s.get(key))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
}

fn live<J: Js>(js: J, key: &'static str) -> JsResult<J> {
    js.get_static(&js.global()?, key)
}

mod around;
mod batch;
mod before;
mod body;
mod policy;
mod prepare;
mod review;
mod server;

pub(super) fn install<J: Js>(js: J) -> JsResult<J> {
    let api = operations(js)?;
    for (name, entry) in [
        ("prepareEffects", js.entry("prepare-effects", prepare::effects)?),
        ("prepareCall", js.entry("prepare-call", prepare::call)?),
        ("failure", js.entry("tool-failure", prepare::failed)?),
        (
            "hostMessage",
            js.entry("tool-message", |js, [cause, _, _]| prepare::message(js, cause))?,
        ),
        ("serverFacts", js.entry("server-facts", server::facts)?),
        ("serverTool", js.entry("server-tool", server::select)?),
        ("describe", js.entry("server-describe", server::describe)?),
        ("exception", js.entry("server-exception", server::exception)?),
    ] {
        js.set_static(&api, name, &entry)?;
    }
    Ok(api)
}

fn operations<J: Js>(js: J) -> JsResult<J> {
    js.record_static(&[
        ("programOpen", js.entry("program-open", program::open)?),
        ("programStart", js.entry("program-start", program::start)?),
        ("programLoad", js.entry("program-load", program::load)?),
        ("programRelease", js.entry("program-release", program::release)?),
        ("programResult", js.entry("program-result", program::result)?),
        (
            "authorityGeneration",
            js.entry("authority-generation", authority::generation)?,
        ),
        ("attach", js.entry("program-attach", attachment::attach)?),
        ("programFacts", js.entry("program-facts", admission::facts)?),
        ("programQuestion", js.entry("program-question", admission::question)?),
        ("programReply", js.entry("program-reply", admission::reply)?),
        ("programAdmission", js.entry("program-admission", admission::admit)?),
        ("authorityParse", js.entry("authority-parse", authority::parse)?),
        ("capture", js.entry("tool-capture", capture)?),
        ("timerFire", js.entry("tool-timer-fire", deadline::fire)?),
        ("timerCheck", js.entry("tool-timer-check", deadline::check)?),
        ("timerRead", js.entry("tool-timer-read", deadline::read)?),
        ("timerRace", js.entry("tool-timer-race", deadline::race)?),
        ("timerFinish", js.entry("tool-timer-finish", deadline::finish)?),
        ("timerWatch", js.entry("tool-timer-watch", deadline::watch)?),
        ("request", js.entry("tool-request", approval::request)?),
        ("deny", js.entry("tool-deny", approval::deny)?),
        ("perform", js.entry("tool-policy-wave", policy::perform)?),
        ("permission", js.entry("tool-permission", approval::permission)?),
        ("broker", js.entry("tool-broker", approval::receipt)?),
        ("around", js.entry("tool-around", around::dispatch)?),
        ("aroundNext", js.entry("tool-around-next", around::next)?),
        ("aroundPost", js.entry("tool-around-post", around::post)?),
        ("aroundClose", js.entry("tool-around-close", detached::close)?),
        ("aroundFinish", js.entry("tool-around-finish", detached::finish)?),
        ("aroundPerform", js.entry("tool-around-perform", detached::perform)?),
        ("watch", js.entry("tool-watch", around::watch)?),
        ("capability", js.entry("tool-capability", batch::capability)?),
        ("link", js.entry("tool-link", batch::link)?),
        ("drain", js.entry("tool-drain", batch::drain)?),
        ("dispose", js.entry("tool-dispose", batch::dispose)?),
        ("takeSlot", js.entry("tool-take-slot", batch::take_slot)?),
        ("publish", js.entry("tool-publish", batch::publish)?),
        ("wave", js.entry("tool-wave", batch::wave)?),
        ("execute", js.entry("tool-execute", body::execute)?),
        ("render", js.entry("tool-render", body::render)?),
        ("add", js.entry("tool-add", body::add)?),
        ("classify", js.entry("tool-classify", body::classify)?),
        ("outcome", js.entry("tool-outcome", body::outcome)?),
        ("review", js.entry("tool-review", review::start)?),
        (
            "before",
            js.entry("tool-before", |js, [state, _, _]| before::before(js, state))?,
        ),
    ])
}
fn descriptor_facts<J: Js>(js: J, port: &J::Value, input: &J::Value) -> JsResult<J, u32> {
    let hooks = js.get_object_static(port, "reflection")?;
    super::descriptor_graph::facts(js, input.clone(), &hooks, &js.undefined())
}

fn named<J: Js>(js: J, kind: &str) -> JsResult<J> {
    js.record(&[("kind", js.string(kind))])
}

fn matches<J: Js>(js: J, v: &J::Value, key: &str, s: &str) -> JsResult<J, bool> {
    Ok(js.equal(&js.get(v, key)?, &js.string(s)))
}

fn promise<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&live(js, "Promise")?, "resolve", &[value])
}

fn assign<J: Js>(js: J, values: &[J::Value]) -> JsResult<J> {
    js.call(&live(js, "Object")?, "assign", values)
}

fn at<J: Js>(js: J, array: &J::Value, key: &J::Value) -> JsResult<J> {
    let n = js
        .numeric(key)
        .ok_or_else(|| js.error("TypeError", "Missing tool index"))?;
    js.get(array, &n.to_string())
}
// An optional field destructured from a callback result has exactly one read.
// Keep this separate from copy_defined, which replicates a guard and a re-read.
fn optional<J: Js>(js: J, target: &J::Value, key: &str, value: J::Value) -> JsResult<J, ()> {
    if !js.is_undefined(&value) {
        js.set(target, key, &value)?;
    }
    Ok(())
}
fn send<J: Js>(js: J, owner: &J::Value, value: J::Value) -> JsResult<J> {
    js.call(&js.get(owner, "mailbox")?, "post", &[value])
}
fn error_id<J: Js>(js: J, owner: &J::Value, cause: J::Value) -> JsResult<J> {
    js.call(&js.get(owner, "cap")?, "error", &[cause])
}
fn reject<J: Js>(js: J, owner: &J::Value, pending: &J::Value, reply: &J::Value) -> JsResult<J> {
    let cause = js.call(&js.get(owner, "cap")?, "getError", &[js.get(reply, "error")?])?;
    js.call(pending, "reject", &[cause])
}

fn take<J: Js>(js: J, owner: &J::Value, request: J::Value, scope: J::Value) -> JsResult<J> {
    let waiting = js.get_object_static(owner, "waiting")?;
    let key = std::slice::from_ref(&request);
    let row = js.call_static(&waiting, "get", key)?;
    if js.is_undefined(&row) || !js.equal(&js.get_object_static(&row, "scope")?, &scope) {
        return Err(js.error("Error", missing("continuation")));
    }
    js.call_static(&waiting, "delete", key)?;
    Ok(row)
}

fn capture<J: Js>(js: J, [source, _, _]: [J::Value; 3]) -> JsResult<J> {
    let row = js.record_static(&[("name", js.get_static(&source, "name")?)])?;
    for key in ["rewritesArguments", "before", "permission", "denied", "around", "after"] {
        let value = js.get_static(&source, key)?;
        let method = match js.type_of(&value) {
            Type::Undefined => continue,
            // int32y tool-capture.ts:10
            Type::Function => js.call_labeled(&value, ("bind", "method.bind"), std::slice::from_ref(&source))?,
            _ => value,
        };
        js.set_static(&row, key, &method)?;
    }
    js.call_static(&live(js, "Object")?, "freeze", &[row])
}
