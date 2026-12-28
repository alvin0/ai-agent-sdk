//! A journal write would interrupt a turn. Queue follow-ups for the next wake.
use super::{Js, JsResult, Run};
use crate::js_glue::Type;
impl<J: Js> Run<J> {
    pub(super) fn followup(&self, op: &str) -> JsResult<J> {
        let j = self.js;
        let [routes, owner] = j.read_slots(&self.state, ["routes", "history"])?;
        let route = j.call_static(&routes, "get", &[owner])?;
        if op == "injectTurn" {
            if !j.truthy(&route) {
                return Ok(j.undefined());
            }
            let input = self.get("input")?;
            if j.type_of(&input) != Type::String && !j.equal(&j.get_static(&input, "role")?, &j.string("user")) {
                return Err(j.error("TypeError", "agent input message must have role user"));
            }
            j.write_slot(&route, "injected", &j.boolean(true))?;
            let port = j.get_static(&route, "port")?;
            let inject = j.get_static(&port, "inject")?;
            let stringify = self.live_method("JSON", "stringify")?;
            let message = j.record_static(&[("input", input), ("id", self.call("runTraceId", &[])?)])?;
            return j
                .invoke(&inject, &port, &[stringify(message)?])
                .map_err(|error| crate::js_glue::session::flow::refused_entry(j, error));
        }
        let active = j.truthy(&j.opt_get_static(&route, "injected")?);
        if op == "hasTurnInput" {
            return if active {
                j.call_static(&j.get_static(&route, "port")?, "hasUnansweredInput", &[])
            } else {
                Ok(j.undefined())
            };
        }
        let snapshot = self.get("snapshot")?;
        if !active {
            return Ok(snapshot);
        }
        let parse = self.live_method("JSON", "parse")?;
        let packet = j.call_static(&j.get_static(&route, "port")?, "checkpoint", &[])?;
        let history = j.get_static(&parse(packet)?, "history")?;
        let queued = j.get_static(&history, "queued")?;
        if !j.truthy(&j.opt_get_static(&queued, "length")?) {
            return Ok(snapshot);
        }
        let entries = j.call_static(&j.get_static(&snapshot, "entries")?, "concat", &[queued])?;
        self.call("deepFreeze", &[self.copy(snapshot, &[("entries", entries)])?])
    }
}
