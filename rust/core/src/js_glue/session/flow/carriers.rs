//! Remaining run preparation calls for members and callbacks. The binding owns projection.
use super::{Flow, Js, JsResult};

impl<J: Js> Flow<J> {
    pub(super) fn select(&self, slots: J::Value, tools: &J::Value) -> JsResult<J> {
        self.h("selectTools", &[tools.clone(), slots])
    }
    pub(super) fn worker_handles(&self, prepared: &J::Value, lead: &J::Value, catalog: &J::Value) -> JsResult<J> {
        let js = self.js;
        if !self.flag(prepared, "useLeadTools")? {
            return js.get_static(catalog, "tools");
        }
        let base = super::inherited_tools(js, &self.host, &self.state(lead)?)?;
        let slots = js.get_static(prepared, "skillSelection")?;
        if js.is_undefined(&slots) {
            return Ok(base);
        }
        let [lead, worker] = js.read_slots(&slots, ["lead", "worker"])?;
        let tools = self.select(lead, &base)?;
        let skills = self.select(worker, &js.get_static(catalog, "tools")?)?;
        js.call_static(&tools, "concat", &[skills])
    }
    pub(super) fn surface(&self, owner: &J::Value, profile: &J::Value, tools: &J::Value) -> JsResult<J, [J::Value; 3]> {
        let js = self.js;
        let native = js.get_static(&js.get_static(owner, "definition")?, "nativeTools")?;
        let [surface, interactive] = js.read_slots(profile, ["surface", "interactive"])?;
        self.project_surface(surface, interactive, (tools, native))
    }
    pub(super) fn project_surface(
        &self,
        layout: J::Value,
        interactive: J::Value,
        (tools, native): (&J::Value, J::Value),
    ) -> JsResult<J, [J::Value; 3]> {
        let receipt = self.h("projectSurface", &[layout, interactive, tools.clone(), native])?;
        self.js
            .read_slots(&receipt, ["schemas", "staticSchemaCount", "modelTools"])
    }
}
