//! Remaining run preparation calls for members and callbacks. The binding owns projection.
use super::{Flow, Js, JsResult, drive::Prepared};
use crate::js_glue::session::type_error;

impl<J: Js> Flow<J> {
    pub(super) fn effects(&self, frame: &Prepared<J::Value>, slots: &J::Value, model: J::Value) -> JsResult<J> {
        let js = self.js;
        let request = &frame.model.request;
        let owners = js.get_static(&self.host, "messageOwners")?;
        let engine = js.get_static(&frame.setup.state, "engine")?;
        js.call_static(&owners, "set", &[request.clone(), engine.clone()])?;
        let effects = self.h(
            "runEffects",
            &[
                js.get_static(&frame.setup.inputs, "registry")?,
                request.clone(),
                frame.setup.tools.clone(),
                model,
                js.undefined(),
                slots.clone(),
                frame.ids.first.clone(),
            ],
        )?;
        crate::js_glue::caller_store::errors(js, &engine, &effects)?;
        Ok(effects)
    }

    pub(super) fn select(&self, slots: J::Value, tools: &J::Value) -> JsResult<J> {
        self.h("selectTools", &[tools.clone(), slots])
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
    pub(super) fn make_transport(&self, binding: J::Value, config: J::Value) -> JsResult<J> {
        let js = self.js;
        let memory = js.get_static(&binding, "memory")?;
        let owner = js.opt_get_static(&memory, "callerMemory")?;
        if js.truthy(&owner) {
            js.set_static(&config, "callerMemory", &js.number(1.0))?;
        }
        let engine = js
            .construct(&js.get_static(&binding, "engine")?, &[js.stringify(config)?])
            .map_err(|error| type_error(js, error))?;
        let history = js.get_static(&binding, "history")?;
        if js.truthy(&memory) && !js.truthy(&owner) {
            js.call_static(&engine, "attachMemory", &[memory])?;
        }
        if js.truthy(&history) || js.truthy(&owner) {
            crate::js_glue::caller_store::session(js, &engine, &history, owner)?;
        }
        if js.truthy(&history) {
            js.call_static(&engine, "attachHistory", &[history])?;
        }
        self.h("transport", &[engine])
    }
}
