use super::drive::{Prepared, Setup};
use super::{Flow, Js, JsResult};

impl<J: Js> Flow<J> {
    pub(super) fn effects(&self, frame: &Prepared<J::Value>, slots: &J::Value, model: J::Value) -> JsResult<J> {
        let js = self.js;
        let request = &frame.model.request;
        let owners = js.get_static(&self.host, "messageOwners")?;
        let engine = js.get_static(&frame.setup.state, "engine")?;
        js.call_static(&owners, "set", &[request.clone(), engine])?;
        self.h(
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
        )
    }
    // The worker options read the first slots, so these fields follow them.
    pub(super) fn context(&self, d: &J::Value, frame: &Prepared<J::Value>, slots: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let Setup {
            owner,
            definition,
            profile,
            stream,
            ..
        } = &frame.setup;
        let maintained = !self.is(profile, "compaction", "disabled")?;
        js.extend(
            slots,
            &[
                ("publishEvents", js.get_static(&frame.setup.run, "publish")?),
                ("notifyProgramStream", js.opt_get_static(stream, "notify")?),
                (
                    "validateOutput",
                    js.get_static(&frame.setup.invocation, "validateOutput")?,
                ),
                ("userInput", self.broker(owner, profile)?),
                ("observation", frame.extras.observation.clone()),
                ("logger", js.opt_get_static(&frame.setup.config, "logger")?),
                ("sealing", js.opt_get_static(stream, "sealing")?),
                ("contextSections", js.get_static(owner, "contextSections")?),
                (
                    "contextScope",
                    js.record_static(&[
                        ("agentId", js.get_static(definition, "id")?),
                        ("conversationId", js.get_static(owner, "conversationId")?),
                    ])?,
                ),
                ("hasNativeTools", js.get_static(profile, "hasNativeTools")?),
                ("maintain", self.capability(d, maintained, Self::maintain)?),
            ],
        )?;
        self.h("sessionTimers", &[owner.clone(), slots.clone()])?;
        Ok(())
    }
    // Snapshot each group separately. A getter in an earlier group can
    // replace handles in a later group, but not in its own snapshot.
    fn ordered(&self, layout: &J::Value, key: &str, groups: &J::Value) -> JsResult<J> {
        let js = self.js;
        let project = |item: J::Value| {
            if key == "question" {
                js.get_static(&item, "name")
            } else {
                Ok(item)
            }
        };
        let mut out = Vec::new();
        for section in js.elements(&js.get(layout, key)?)? {
            let name = js.text(&section).unwrap_or_default();
            for item in js.elements(&self.h("handles", &[js.get(groups, &name)?])?)? {
                out.push(project(item)?);
            }
        }
        js.array(&out)
    }
    pub(super) fn project_surface(
        &self,
        layout: J::Value,
        interactive: J::Value,
        (tools, native): (&J::Value, J::Value),
    ) -> JsResult<J, [J::Value; 3]> {
        let js = self.js;
        let mut schemas = Vec::new();
        let mut ends = Vec::new();
        for section in js.elements(&js.get_static(&layout, "schemas")?)? {
            match js.text(&section).as_deref() {
                Some("callable") => {
                    let batch = self.h(
                        "projectCallable",
                        &[tools.clone(), js.get_static(&self.host, "toolSchema")?],
                    )?;
                    schemas.extend(js.elements(&batch)?);
                }
                Some("clarification") => {
                    schemas.push(self.h("clarificationSchema", std::slice::from_ref(&interactive))?)
                }
                Some("selfCheck") => schemas.push(self.h("selfCheckSchema", &[])?),
                _ => {}
            }
            ends.push((section, schemas.len()));
        }
        let boundary = js.get_static(&layout, "runtimeAfter")?;
        let count = ends
            .into_iter()
            .rev()
            .find(|(section, _)| js.equal(section, &boundary))
            .map_or_else(|| js.undefined(), |(_, n)| js.number(n as f64));
        let schemas = js.array(&schemas)?;
        let groups = js.record_static(&[("schemas", schemas.clone()), ("native", native)])?;
        let model = self.ordered(&layout, "model", &groups)?;
        Ok([schemas, count, model])
    }
    pub(super) fn project_program(
        &self,
        d: &J::Value,
        catalog: J::Value,
        (tools, question): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let chosen = self.project(&tools)?;
        let schemas = js.get_static(d, "schemas")?;
        let slice = js.get_static(&schemas, "slice")?;
        let controls = js.invoke(&slice, &schemas, &[js.get_static(&catalog, "trailing")?])?;
        let native = js.get_static(&js.get_static(d, "definition")?, "nativeTools")?;
        let layout = js.get_static(&js.get_static(d, "profile")?, "surface")?;
        let groups = js.record_static(&[
            ("chosen", chosen.clone()),
            ("controls", controls),
            ("native", native),
            ("question", question),
        ])?;
        let all = self.ordered(&layout, "program", &groups)?;
        let result = js.record_static(&[
            ("tools", self.h("handles", &[tools])?),
            ("schemas", chosen),
            ("allSchemas", all.clone()),
            ("mode", js.get_static(&catalog, "mode")?),
        ])?;
        let names = self.ordered(&layout, "question", &groups)?;
        let object = js.global_value("Object")?;
        let assign = js.get_static(&object, "assign")?;
        let widths = self.h(
            "programRequestWidths",
            &[
                js.get_static(&js.get_static(d, "inputs")?, "maxModelRequestBytes")?,
                js.get_static(d, "request")?,
                all,
                names,
                js.get_static(d, "forced")?,
            ],
        )?;
        js.invoke(&assign, &object, &[result, widths])
    }
}
