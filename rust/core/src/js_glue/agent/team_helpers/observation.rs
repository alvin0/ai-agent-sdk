//! The team observation view: a binding from `connectObservation` that records timeline data,
//! member lifecycle facts and snapshots, and composes member session options.

use super::super::super::{Js, JsResult};
use super::hook;

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let at = |index: &str| js.get(args, index);
    let this = at("1")?;
    if action == "init" {
        let input = [at("2")?, at("3")?, at("4")?, at("5")?, at("6")?];
        js.set(&this, "binding", &hook(js, hooks, "connectObservation", &input)?)?;
        return Ok(js.undefined());
    }
    let binding = js.get(&this, "binding")?;
    let call = |op: &str, input: Option<J::Value>| {
        let mut args = vec![js.string(op)];
        args.extend(input);
        js.call(&binding, "call", &args)
    };
    let fields = |keys: &[&str], values: &[&str]| -> JsResult<J> {
        let mut entries = Vec::new();
        for (key, index) in keys.iter().zip(values) {
            entries.push((*key, at(index)?));
        }
        js.record(&entries)
    };
    match action {
        "child" => call("child", None),
        "bindProgress" => js.call(&binding, "bind", &[at("2")?]),
        "record" => js.call(&binding, "record", &[at("2")?]),
        "attach" => {
            let member = at("2")?;
            let mut entries = Vec::new();
            for key in ["name", "agentId", "role", "conversationId", "status"] {
                entries.push((key, js.get(&member, key)?));
            }
            call("attach", Some(js.record(&entries)?))
        }
        "input" => call("input", Some(fields(&["member"], &["2"])?)),
        "accepted" => call("accepted", Some(fields(&["member", "sender"], &["2", "3"])?)),
        "wake" => call("wake", Some(fields(&["member", "reason", "sender"], &["2", "3", "4"])?)),
        "outcome" => {
            let outcome = at("3")?;
            let pair = js.record(&[
                ("kind", js.get(&outcome, "kind")?),
                ("status", js.get(&outcome, "status")?),
            ])?;
            let input = js.record(&[("member", at("2")?), ("outcome", pair), ("report", at("4")?)])?;
            call("outcome", Some(input))
        }
        "snapshot" => {
            let mut views = Vec::new();
            for member in js.elements(&at("2")?)? {
                views.push(js.record(&[
                    ("name", js.get(&member, "name")?),
                    ("status", js.get(&member, "status")?),
                ])?);
            }
            let snapshot = call("snapshot", Some(js.array(&views)?))?;
            hook(js, hooks, "deepCloneFreeze", &[snapshot])
        }
        "clear" => call("clear", None),
        "sessionOptions" => js.call(&binding, "options", &[at("2")?, at("3")?]),
        _ => Err(js.error("TypeError", "Unknown team observation command")),
    }
}
