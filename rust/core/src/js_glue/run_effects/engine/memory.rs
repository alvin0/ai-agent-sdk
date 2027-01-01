//! The memory facade keeps its public identity when a session detaches.
//! Check its live owner at the start of every operation, including snapshots.
use super::{Args, Js, JsResult, Run};
use crate::js_glue::callback::member;
use crate::js_glue::session_memory;
impl<J: Js> Run<J> {
    pub(super) fn linked_memory(&self) -> JsResult<J> {
        let j = self.js;
        let [initial, mut memory] = j.read_slots(&self.state, ["initialItems", "memory"])?;
        let initial = if j.is_undefined(&initial) {
            j.array(&[])?
        } else {
            initial
        };
        if j.is_undefined(&memory) {
            let prototype = j.get_static(&self.field("host", "AgentMemory")?, "prototype")?;
            memory = j.call_static(&j.global_value("Object")?, "create", &[prototype])?;
        }
        self.publish_items(&initial)?;
        let records = j.record_static(&[
            ("store", self.bind(Self::memory_store)?),
            ("forget", self.bind(Self::memory_forget)?),
            ("items", self.bind(Self::memory_items)?),
            ("snapshot", self.bind(|s, _| s.memory_snapshot())?),
            ("capture", self.bind(Self::memory_capture)?),
            ("rewrite", self.bind(Self::memory_rewrite)?),
            ("render", self.bind(Self::memory_render)?),
        ])?;
        j.call_static(
            &j.global_value("Object")?,
            "assign",
            &[memory, j.record_static(&[("records", records)])?],
        )
    }
    fn publish_items(&self, items: &J::Value) -> JsResult<J, ()> {
        let j = self.js;
        let pairs = j.entry("memoryItem", |j, [item, ..]| {
            j.array(&[j.get_static(&item, "id")?, item])
        })?;
        let pairs = j.call_static(items, "map", &[pairs])?;
        self.put("published", &j.new_instance("Map", &[pairs])?)
    }
    fn memory_items(&self, _: Args<J>) -> JsResult<J> {
        let j = self.js;
        let items = j.get_static(&self.memory_snapshot()?, "items")?;
        let items = session_memory::reuse_items(j, &items, self.get("published")?)?;
        self.publish_items(&items)?;
        self.live_method("Object", "freeze")?(items)
    }
    fn memory_read(&self, key: &'static str, args: &[J::Value]) -> JsResult<J> {
        let encoded = self.js.call_static(&self.parent("port")?, key, args)?;
        self.host("parseFrozen", &[encoded])
    }
    fn memory_snapshot(&self) -> JsResult<J> {
        let j = self.js;
        let detached = self.call("closed", &[])?;
        if j.is_undefined(&detached) {
            self.memory_read("memorySnapshot", &[])
        } else {
            // int32y run-engine-memory.ts:24
            j.call_labeled(&detached, ("snapshot", "detached.snapshot"), &[])
        }
    }
    fn memory_render(&self, [max, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let detached = self.call("closed", &[])?;
        if j.is_undefined(&detached) {
            self.memory_read("memoryRender", &[session_memory::render_limit(j, max)?])
        } else {
            // int32y run-engine-memory.ts:61
            j.call_labeled(&detached, ("render", "detached.render"), &[max])
        }
    }
    fn memory_forget(&self, [id, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let detached = self.call("closed", &[])?;
        let args = std::slice::from_ref(&id);
        let removed = if j.is_undefined(&detached) {
            j.call_static(&self.parent("port")?, "memoryForget", args)?
        } else {
            // int32y run-engine-memory.ts:41
            j.call_labeled(&detached, ("forget", "detached.forget"), args)?
        };
        if j.truthy(&removed) {
            j.call_static(&self.get("published")?, "delete", args)?;
        }
        Ok(removed)
    }
    fn memory_item(&self, item: J::Value) -> JsResult<J> {
        let j = self.js;
        if !j.nullish(&item) {
            member(j, &self.get("published")?, "set")?(&[j.get_static(&item, "id")?, item.clone()])?;
        }
        Ok(item)
    }
    fn memory_write(&self, key: &'static str, fields: &[(&'static str, J::Value)]) -> JsResult<J> {
        let j = self.js;
        let port = self.parent("port")?;
        let method = j.get_static(&port, key)?;
        let stringify = self.live_method("JSON", "stringify")?;
        let payload = j.record_static(fields)?;
        j.extend(&payload, &[("stamp", self.host("runStamp", &[])?)])?;
        j.invoke(&method, &port, &[stringify(payload)?])
    }
    fn memory_store(&self, [seed, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let detached = self.call("closed", &[])?;
        let item = if j.is_undefined(&detached) {
            let seed = crate::js_glue::memory_host::capture_seed(j, &seed)?;
            let data = self.memory_write("memoryRemember", &[("seed", seed)])?;
            let record = self.host("parseFrozen", &[data])?;
            if let Some(message) = j.text(&j.get_static(&record, "rangeError")?) {
                return Err(j.error("RangeError", &message));
            }
            record
        } else {
            // int32y run-engine-memory.ts:36
            j.call_labeled(&detached, ("remember", "detached.remember"), &[seed])?
        };
        self.memory_item(item)
    }
    fn memory_capture(&self, [message, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let detached = self.call("closed", &[])?;
        let item = if j.is_undefined(&detached) {
            self.host(
                "parseFrozen",
                &[self.memory_write("memoryCapture", &[("message", message)])?],
            )?
        } else {
            // int32y run-engine-memory.ts:50
            j.call_labeled(
                &detached,
                ("captureOriginalObjective", "detached.captureOriginalObjective"),
                &[message],
            )?
        };
        if j.nullish(&item) {
            Ok(j.undefined())
        } else {
            self.memory_item(item)
        }
    }
    fn memory_rewrite(&self, [originals, rewritten, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let detached = self.call("closed", &[])?;
        if j.is_undefined(&detached) {
            self.memory_write("memoryRewrite", &[("originals", originals), ("rewritten", rewritten)])?;
        } else {
            // int32y run-engine-memory.ts:56
            j.call_labeled(
                &detached,
                ("rewriteCapturedObjective", "detached.rewriteCapturedObjective"),
                &[originals, rewritten],
            )?;
        }
        Ok(j.undefined())
    }
}
