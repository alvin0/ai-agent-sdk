//! Live tool effects. Entry functions never retain a host value. Each invocation
//! supplies its own context so nested and detached callbacks cannot cross runs.
use super::{Js, JsResult, Type, callback::bind_shared};
mod admission;
mod approval;
mod attachment;
pub(super) use attachment::attach;
mod authority;
mod child;
pub(super) mod control;
mod deadline;
mod lifecycle;
mod program;
pub(super) mod question;
mod setup;

use std::{collections::HashMap, sync::LazyLock};

static CONTRACT: LazyLock<serde_json::Value> = LazyLock::new(crate::tool::host::contract);

// Every tool call reads several of these. One lookup by full path replaces a
// JSON pointer walk, which allocates for each segment.
static LABELS: LazyLock<HashMap<String, serde_json::Value>> = LazyLock::new(|| {
    let mut rows = HashMap::new();
    flatten(String::new(), &CONTRACT, &mut rows);
    rows
});

fn flatten(path: String, value: &serde_json::Value, rows: &mut HashMap<String, serde_json::Value>) {
    match value {
        serde_json::Value::Object(fields) => {
            for (key, field) in fields {
                flatten(format!("{path}/{key}"), field, rows);
            }
        }
        serde_json::Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                flatten(format!("{path}/{index}"), item, rows);
            }
        }
        leaf => {
            rows.insert(path, leaf.clone());
        }
    }
}

fn label(path: &str) -> &'static str {
    LABELS.get(path).and_then(serde_json::Value::as_str).unwrap_or_default()
}

fn flag(path: &str) -> bool {
    LABELS
        .get(path)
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

pub(super) mod batch;
mod body;
mod policy;
mod prepare;
mod reply;
pub(super) use reply::{diagnostic, ending, fatal};
mod server;
mod single;
pub(super) mod spill;
pub(super) use body::classify;

pub(super) fn install<J: Js>(js: J) -> JsResult<J> {
    let api = operations(js)?;
    for (name, entry) in [
        (
            "leaseStore",
            js.entry("lease-store", |js, [s, value, _]| js.call_static(&s, "store", &[value]))?,
        ),
        (
            "leaseCapability",
            js.entry("lease-capability", |js, [s, id, _]| {
                js.call_static(&s, "capability", &[id])
            })?,
        ),
        ("registerHooks", js.entry("register-hooks", lifecycle::capture)?),
        ("childStep", js.entry("child-step", child::drive)?),
        ("hookTiming", js.entry("hook-timing", lifecycle::timing)?),
        ("dispatchCapture", js.entry("dispatch-capture", setup::capture)?),
        ("defaults", js.entry("registry-defaults-capture", setup::defaults)?),
        (
            "prepareEffects",
            js.function5(move |input| prepare::effects(js, input))?,
        ),
        ("fault", js.entry("tool-fault", reply::fault)?),
        ("singlePrepare", js.entry("single-prepare", single::prepare)?),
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
        (
            "authorityGeneration",
            js.entry("authority-generation", authority::generation)?,
        ),
        ("attach", js.entry("program-attach", attachment::attach)?),
        ("programFacts", js.entry("program-facts", admission::facts)?),
        ("programAdmission", js.entry("program-admission", admission::admit)?),
        ("authorityParse", js.entry("authority-parse", authority::parse)?),
        ("capture", js.entry("tool-capture", capture)?),
        ("request", js.entry("tool-request", approval::request)?),
        ("deny", js.entry("tool-deny", approval::deny)?),
        ("perform", js.entry("tool-policy-wave", policy::perform)?),
        ("permission", js.entry("tool-permission", approval::permission)?),
        ("broker", js.entry("tool-broker", approval::receipt)?),
        (
            "bodyResult",
            js.entry("tool-body-result", |js, [json, timed, _]| {
                use crate::run_engine::{body_result, late_body_result};
                let read = if js.truthy(&timed) {
                    late_body_result
                } else {
                    body_result
                };
                let text = read(&js.text(&json).unwrap_or_default()).map_err(|e| js.error("Error", &e.to_string()))?;
                js.parse(js.string(&text))
            })?,
        ),
        ("deadline", js.entry("tool-deadline", deadline::drive)?),
        ("capability", js.entry("tool-capability", batch::capability)?),
        ("link", js.entry("tool-link", batch::link)?),
        ("execute", js.entry("tool-execute", body::execute)?),
        ("authoredBody", js.entry("tool-authored-body", body::authored)?),
        ("renderBody", js.entry("tool-render", body::render)?),
        ("bodyFailed", js.entry("tool-body-failed", prepare::failed)?),
        ("add", js.entry("tool-add", body::add)?),
        ("classify", js.entry("tool-classify", body::classify)?),
        ("outcome", js.entry("tool-outcome", body::outcome)?),
        (
            "authored",
            js.entry("tool-authored", |js, [host, content, meta]| {
                reply::authored(js, &host, &meta, Some(content))
            })?,
        ),
        (
            "hookFault",
            js.entry("hook-fault", |js, [owner, cause, _]| {
                reply::hook_fault(js, &owner, cause)
            })?,
        ),
    ])
}
fn descriptor_facts<J: Js>(js: J, port: &J::Value, input: &J::Value) -> JsResult<J, u32> {
    let hooks = js.get_object_static(port, "reflection")?;
    super::descriptor_graph::facts(js, input.clone(), &hooks, &js.undefined())
}

fn named<J: Js>(js: J, kind: &str) -> JsResult<J> {
    js.record_static(&[("kind", js.string(kind))])
}

fn matches<J: Js>(js: J, v: &J::Value, key: &str, s: &str) -> JsResult<J, bool> {
    Ok(js.equal(&js.get(v, key)?, &js.string(s)))
}

fn promise<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call_static(&live(js, "Promise")?, "resolve", &[value])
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
    js.call_static(&js.get_static(owner, "mailbox")?, "post", &[value])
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
        js.define(&row, key, &method)?;
    }
    js.call_static(&live(js, "Object")?, "freeze", &[row])
}

// Destructuring reports the source expression, unlike a plain member read.
pub(super) fn require_destructurable<J: Js>(js: J, value: &J::Value, field: &str, source: &str) -> JsResult<J, ()> {
    let kind = match js.type_of(value) {
        Type::Undefined => "undefined",
        Type::Null => "null",
        _ => return Ok(()),
    };
    Err(js.error(
        "TypeError",
        &format!("Cannot destructure property '{field}' of '{source}' as it is {kind}."),
    ))
}
