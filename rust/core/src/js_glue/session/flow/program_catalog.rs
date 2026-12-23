//! Program calls resolve their tool on each dispatch, because a registry can
//! replace a callback between model requests.
use super::{Flow, Js, JsResult};
use std::slice::from_ref;

impl<J: Js> Flow<J> {
    pub(super) fn program_catalog(&self, fields: &[(&'static str, J::Value)]) -> JsResult<J> {
        let js = self.js;
        let state = js.record_static(fields)?;
        let [runtime, count] = js.read_slots(&state, ["runtime", "count"])?;
        let length = |value| js.numeric(value).unwrap_or(f64::NAN);
        let trailing = length(&count) + length(&js.get_static(&runtime, "length")?);
        js.record_static(&[
            ("trailing", js.number(trailing)),
            ("source", self.bind(&state, Self::program_source)?),
            ("mode", self.bind(&state, Self::program_mode)?),
        ])
    }
    fn program_source(&self, state: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let name = args.first().cloned().unwrap_or_else(|| js.undefined());
        let [registry, defined, tools, runtime] = js.read_slots(state, ["registry", "defined", "tools", "runtime"])?;
        let mut tool = js.undefined();
        for candidate in js.elements(&tools)? {
            if js.equal(&js.get_static(&candidate, "name")?, &name) {
                tool = candidate;
                break;
            }
        }
        if !js.truthy(&registry) || !js.truthy(&tool) {
            return Ok(tool);
        }
        for fixed in [defined, runtime] {
            if js.truthy(&js.call_static(&fixed, "includes", from_ref(&tool))?) {
                return Ok(tool);
            }
        }
        js.call_labeled(&registry, ("get", "registry.get"), &[name])
    }
    fn program_mode(&self, state: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let at = |index: usize| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        let (tool, input) = (at(0), at(1));
        let registry = js.get_static(state, "registry")?;
        if !js.nullish(&registry) {
            let name = js.get_static(&tool, "name")?;
            let mode = js.call_labeled(
                &registry,
                ("executionMode", "registry?.executionMode"),
                &[name, input.clone()],
            )?;
            if !js.nullish(&mode) {
                return Ok(mode);
            }
        }
        let safe = js.opt_call_labeled(&tool, ("isConcurrencySafe", "tool.isConcurrencySafe"), &[input])?;
        Ok(js.boolean(js.equal(&safe, &js.boolean(true))))
    }
}
