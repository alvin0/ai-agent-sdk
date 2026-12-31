//! Program calls resolve their tool on each dispatch, because a registry can
//! replace a callback between model requests.
use super::{Flow, Js, JsResult};
use std::slice::from_ref;

impl<J: Js> Flow<J> {
    pub(super) fn program_catalog(&self, fields: &[(&'static str, J::Value)]) -> JsResult<J> {
        let js = self.js;
        let state = js.record_static(fields)?;
        // Only source tools were spliced into drive.schemas. Managed controls are
        // present in the program dispatch table, but never in that array.
        let [runtime, count] = js.read_slots(&state, ["supplied", "count"])?;
        let length = |value| js.numeric(value).unwrap_or(f64::NAN);
        let trailing = length(&count) + length(&js.get_static(&runtime, "length")?);
        js.record_static(&[
            ("trailing", js.number(trailing)),
            ("source", self.bind(&state, Self::program_source)?),
            ("mode", self.bind(&state, Self::program_mode)?),
        ])
    }
    pub(super) fn program_controls(
        &self,
        drive: &J::Value,
        fixed: J::Value,
        (supplied, runtime): (&J::Value, &J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        if js.equal(supplied, runtime) {
            return Ok(fixed);
        }
        let offset = js.get_static(supplied, "length")?;
        let controls = js.call_static(runtime, "slice", from_ref(&offset))?;
        let [context, model, count] = js.read_slots(drive, ["context", "modelTools", "staticSchemaCount"])?;
        let tail = js.get_static(&context, "trailingSchemas")?;
        let size = |v: &J::Value| {
            js.numeric(v)
                .and_then(|n| n.to_string().parse::<usize>().ok())
                .unwrap_or_default()
        };
        let (after, skills, eager) = if js.numeric(&tail).is_some() {
            (size(&tail), 0, false)
        } else {
            let [after, skills, eager] = js.read_slots(&tail, ["after", "skills", "eager"])?;
            (size(&after), size(&skills), js.truthy(&eager))
        };
        // The shared layout addresses all schemas. The grant capture holds only
        // callable definitions, without the native and deep-mode suffix.
        let schemas = size(&js.get_static(&model, "length")?);
        let suffix = schemas.saturating_sub(size(&count)).saturating_sub(size(&offset));
        let layout = crate::run_engine::stage_request::LeadLayout {
            after: after.saturating_sub(suffix),
            skills,
            eager,
        };
        let tools = layout.merge(js.elements(&fixed)?, js.elements(&controls)?, |tool| {
            js.get_static(tool, "name").map(|name| js.text(&name))
        })?;
        js.array(&tools)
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
