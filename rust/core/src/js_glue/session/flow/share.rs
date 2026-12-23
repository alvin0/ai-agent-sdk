//! The Rust store of an application's AgentMemory, shared by its sessions.
use super::{Flow, Js, JsResult};
use crate::js_glue::Type;
use std::slice::from_ref;

impl<J: Js> Flow<J> {
    /// Return nothing when the application changed the class or its records.
    pub(super) fn shared_memory(&self, memory: &J::Value) -> JsResult<J> {
        let js = self.js;
        let handles = js.get_static(&self.host, "memoryHandles")?;
        let existing = js.call_static(&handles, "get", from_ref(memory))?;
        if !js.is_undefined(&existing) {
            return Ok(existing);
        }
        let field = js.descriptor(memory, &js.string("records"))?;
        let object = js.global_value("Object")?;
        let prototype = js.call_static(&object, "getPrototypeOf", from_ref(memory))?;
        let class = js.get_static(&self.host, "AgentMemory")?;
        if !js.equal(&prototype, &js.get_static(&class, "prototype")?)
            || !js.equal(&js.opt_get_static(&field, "writable")?, &js.boolean(true))
        {
            return Ok(js.undefined());
        }
        let records = js.get_static(&field, "value")?;
        if js.type_of(&js.opt_get_static(&records, "snapshot")?) != Type::Function {
            return Ok(js.undefined());
        }
        let receipt = js.call_static(&records, "snapshot", &[js.boolean(true)])?;
        if js.is_undefined(&js.get_static(&receipt, "config")?) {
            return Ok(js.undefined());
        }
        let packet = js.record_static(&[("at", js.get_static(&self.h("runStamp", &[])?, "at")?)])?;
        js.spread(&packet, receipt)?;
        let create = js.get_static(&self.runtime, "RunMemoryHandle")?;
        let handle = js.construct(&create, &[js.stringify(packet)?])?;
        let open = js.entry("memoryOpen", |js, _| Ok(js.undefined()))?;
        let items = js.call_static(memory, "items", &[])?;
        self.h("linkedMemory", &[handle.clone(), open, memory.clone(), items])?;
        js.call_static(&handles, "set", &[memory.clone(), handle.clone()])?;
        Ok(handle)
    }

    /// Admit the program grants of a run, or return the absent option.
    pub(super) fn program_config(&self, [grants, tools, choice, restricted]: [J::Value; 4]) -> JsResult<J> {
        let js = self.js;
        if !js.truthy(&grants) {
            return Ok(grants);
        }
        let entry = js.record_static(&[
            ("experimentalPrograms", grants),
            ("nativeTools", tools),
            ("toolChoice", choice),
            ("restricted", restricted),
        ])?;
        let admitted = self.h("admitEntry", &[entry, js.string("Programs")])?;
        js.get_static(&js.get_static(&admitted, "plan")?, "programs")
    }
}
