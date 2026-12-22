use super::{Flow, Js, JsResult, drive::Prepared};

impl<J: Js> Flow<J> {
    pub(super) fn drive_inputs(&self, d: &J::Value, owner: &J::Value, state: &J::Value) -> JsResult<J, [J::Value; 5]> {
        let js = self.js;
        let definition = js.get(owner, "definition")?;
        js.set(d, "definition", &definition)?;
        let options = js.get(owner, "options")?;
        js.set(d, "options", &options)?;
        let inputs = self.h("sessionInputs", std::slice::from_ref(&options))?;
        let team = js.get(&inputs, "team")?;
        let tools = js.get(state, "tools")?;
        let profile = self.profile(owner)?;
        for (key, value) in [
            ("inputs", &inputs),
            ("team", &team),
            ("tools", &tools),
            ("profile", &profile),
        ] {
            js.set(d, key, value)?;
        }
        Ok([definition, options, inputs, tools, profile])
    }

    pub(super) fn effects(
        &self,
        frame: &Prepared<J::Value>,
        slots: &J::Value,
        (model, ids, tools): (J::Value, J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let request = &frame.model.request;
        let owners = js.get(&self.host, "messageOwners")?;
        let set = js.get(&owners, "set")?;
        js.invoke(&set, &owners, &[request.clone(), js.get(&frame.setup.state, "engine")?])?;
        self.h(
            "runEffects",
            &[
                js.get(&frame.setup.inputs, "registry")?,
                request.clone(),
                tools,
                model,
                js.undefined(),
                slots.clone(),
                js.get(&ids, "firstModel")?,
            ],
        )
    }

    fn assign_slots(&self, slots: &J::Value, fields: &[(&str, J::Value)]) -> JsResult<J, ()> {
        for (key, value) in fields {
            self.js.set(slots, key, value)?;
        }
        Ok(())
    }
    pub(super) fn identify(&self, d: &J::Value, slots: &J::Value, frame: &Prepared<J::Value>) -> JsResult<J, ()> {
        let js = self.js;
        let setup = &frame.setup;
        let owner = &setup.owner;
        let ids = js.get(d, "ids")?;
        self.assign_slots(
            slots,
            &[
                ("runId", js.get(d, "runId")?),
                ("traceId", js.get(&ids, "reportTraceId")?),
                ("parentSpanId", js.get(&ids, "parentSpanId")?),
                ("conversationId", js.get(owner, "conversationId")?),
                ("agentId", js.get(&setup.definition, "id")?),
                ("forcedSystem", frame.model.forced.clone()),
                ("hooks", js.get(&setup.options, "hooks")?),
                ("policies", js.get(&setup.options, "interceptors")?),
            ],
        )?;
        for name in ["workerTools", "workerTiming"] {
            self.h(name, &[owner.clone(), slots.clone()])?;
        }
        js.set(slots, "publishEvents", &js.get(&setup.run, "publish")?)?;
        js.set(
            slots,
            "notifyProgramStream",
            &js.opt_get(&js.get(d, "stream")?, "notify")?,
        )?;
        js.set(slots, "validateOutput", &js.get(&setup.invocation, "validateOutput")?)
    }
    pub(super) fn context(
        &self,
        (d, slots): (&J::Value, &J::Value),
        frame: &Prepared<J::Value>,
        (broker, maintain): (J::Value, J::Value),
    ) -> JsResult<J, ()> {
        let js = self.js;
        let owner = &frame.setup.owner;
        self.assign_slots(
            slots,
            &[
                ("userInput", broker),
                ("observation", frame.extras.observation.clone()),
                ("logger", js.opt_get(&js.get(d, "configuration")?, "logger")?),
                ("sealing", js.opt_get(&js.get(d, "stream")?, "sealing")?),
                ("contextSections", js.get(owner, "contextSections")?),
                (
                    "contextScope",
                    js.record(&[
                        ("agentId", js.get(&frame.setup.definition, "id")?),
                        ("conversationId", js.get(owner, "conversationId")?),
                    ])?,
                ),
                ("hasNativeTools", js.get(&frame.setup.profile, "hasNativeTools")?),
                ("maintain", maintain),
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
                js.get(&item, "name")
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
    ) -> JsResult<J> {
        let js = self.js;
        let mut schemas = Vec::new();
        let mut ends = Vec::new();
        for section in js.elements(&js.get(&layout, "schemas")?)? {
            match js.text(&section).as_deref() {
                Some("callable") => {
                    let batch = self.h("projectCallable", &[tools.clone(), js.get(&self.host, "toolSchema")?])?;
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
        let boundary = js.get(&layout, "runtimeAfter")?;
        let count = ends
            .into_iter()
            .rev()
            .find(|(section, _)| js.equal(section, &boundary))
            .map_or_else(|| js.undefined(), |(_, n)| js.number(n as f64));
        let schemas = js.array(&schemas)?;
        let groups = js.record(&[("schemas", schemas.clone()), ("native", native)])?;
        let model = self.ordered(&layout, "model", &groups)?;
        js.record(&[
            ("schemas", schemas),
            ("staticSchemaCount", count),
            ("modelTools", model),
        ])
    }
    pub(super) fn project_program(
        &self,
        d: &J::Value,
        catalog: J::Value,
        (tools, question): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let chosen = self.project(&tools)?;
        let schemas = js.get(d, "schemas")?;
        let slice = js.get(&schemas, "slice")?;
        let controls = js.invoke(&slice, &schemas, &[js.get(&catalog, "trailing")?])?;
        let native = js.get(&js.get(d, "definition")?, "nativeTools")?;
        let layout = js.get(&js.get(d, "profile")?, "surface")?;
        let groups = js.record(&[
            ("chosen", chosen.clone()),
            ("controls", controls),
            ("native", native),
            ("question", question),
        ])?;
        let all = self.ordered(&layout, "program", &groups)?;
        let result = js.record(&[
            ("tools", self.h("handles", &[tools])?),
            ("schemas", chosen),
            ("allSchemas", all.clone()),
            ("mode", js.get(&catalog, "mode")?),
        ])?;
        let names = self.ordered(&layout, "question", &groups)?;
        let object = js.global_value("Object")?;
        let assign = js.get(&object, "assign")?;
        let widths = self.h(
            "programRequestWidths",
            &[
                js.get(&js.get(d, "inputs")?, "maxModelRequestBytes")?,
                js.get(d, "request")?,
                all,
                names,
                js.get(d, "forced")?,
            ],
        )?;
        js.invoke(&assign, &object, &[result, widths])
    }
}
