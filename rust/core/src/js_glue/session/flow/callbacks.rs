use super::{Flow, Js, JsResult};

impl<J: Js> Flow<J> {
    pub(super) fn control(&self, d: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let catalog = js.call(&js.get(d, "owner")?, "effectiveCatalog", &[])?;
        if js.nullish(&catalog) {
            return Ok(js.undefined());
        }
        js.call(
            &catalog,
            "get",
            &[args.first().cloned().unwrap_or_else(|| js.undefined())],
        )
    }
    pub(super) fn around(&self, d: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let engine = js.get(&js.get(d, "state")?, "engine")?;
        if js.is_undefined(&js.get(&engine, "takeDetachedAround")?) {
            return self.fail("continuation");
        }
        js.call(
            &engine,
            "takeDetachedAround",
            &[args.first().cloned().unwrap_or_else(|| js.undefined())],
        )
    }
    pub(super) fn source(&self, d: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.call(
            &js.get(d, "catalog")?,
            "source",
            &[args.first().cloned().unwrap_or_else(|| js.undefined())],
        )
    }
    pub(super) fn catalog(&self, d: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let source = if self.is(&js.get(d, "context")?, "programSource", "live")? {
            self.registered(&js.get(d, "owner")?)?
        } else {
            js.get(d, "tools")?
        };
        let runtime = js.get(d, "runtimeTools")?;
        let tools = js.call(&source, "concat", std::slice::from_ref(&runtime))?;
        let definition = js.get(d, "definition")?;
        let catalog = self.h(
            "programCallbacks",
            &[
                js.get(d, "programSource")?,
                js.get(&definition, "tools")?,
                tools.clone(),
                runtime,
                js.get(d, "staticSchemaCount")?,
            ],
        )?;
        js.set(d, "catalog", &catalog)?;
        let chosen = self.project(&tools)?;
        let controls = js.call(&js.get(d, "schemas")?, "slice", &[js.get(&catalog, "trailing")?])?;
        let native = js.get(&definition, "nativeTools")?;
        let surface = js.get(&js.get(d, "profile")?, "surface")?;
        let all = self.combine(
            &js.get(&surface, "program")?,
            &[("chosen", chosen.clone()), ("controls", controls), ("native", native)],
        )?;
        let question = js.get(d, "question")?;
        let extra = if js.is_undefined(&question) {
            js.array(&[])?
        } else {
            js.array(&[question])?
        };
        let result = js.record(&[
            ("tools", js.array(&js.elements(&tools)?)?),
            ("schemas", chosen.clone()),
            ("allSchemas", all.clone()),
            ("mode", js.get(&catalog, "mode")?),
        ])?;
        self.widths(d, result, (chosen, extra, all, surface))
    }
    fn widths(
        &self,
        d: &J::Value,
        result: J::Value,
        (chosen, extra, all, surface): (J::Value, J::Value, J::Value, J::Value),
    ) -> JsResult<J, J::Value> {
        let js = self.js;
        let mut names = Vec::new();
        for group in js.elements(&js.get(&surface, "question")?)? {
            let list = if js.equal(&group, &js.string("chosen")) {
                &chosen
            } else {
                &extra
            };
            for tool in js.elements(list)? {
                names.push(js.get(&tool, "name")?);
            }
        }
        let widths = self.h(
            "programRequestWidths",
            &[
                js.get(&js.get(d, "inputs")?, "maxModelRequestBytes")?,
                js.get(d, "request")?,
                all,
                js.array(&names)?,
                js.get(d, "forced")?,
            ],
        )?;
        js.spread(&result, widths)?;
        Ok(result)
    }
    pub(super) fn skills_start(&self, d: &J::Value, _: &[J::Value]) -> JsResult<J> {
        self.h(
            "follow",
            &[self.bind(d, Self::discover)?, self.bind(d, Self::skills_ready)?],
        )
    }
    fn skills_ready(&self, d: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        self.discovered(&js.get(d, "state")?)?;
        let request = js.get(d, "request")?;
        js.set(
            &request,
            "system",
            &self.system(&js.get(d, "owner")?, js.get(d, "overlay")?, true)?,
        )?;
        if !js.is_undefined(&js.get(d, "forced")?) {
            js.set(d, "forced", &self.forced(js.get(&request, "system")?)?)?;
        }
        js.record(&[
            ("forcedSystem", js.get(d, "forced")?),
            ("requestLimit", self.request_limit(d)?),
        ])
    }
    pub(super) fn tool_sources(&self, d: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let logger = args.first().cloned().unwrap_or_else(|| js.undefined());
        if js.is_undefined(&logger) {
            return self.fail("logger");
        }
        let model = js.get(d, "modelTools")?;
        let signal = js.get(&js.get(d, "scope")?, "signal")?;
        let mut names = Vec::new();
        for tool in js.elements(&model)? {
            names.push(js.get(&tool, "name")?);
        }
        let snapshot = js.call(
            &js.get(d, "prepare")?,
            "call",
            &[js.get(d, "configuration")?, signal, logger, js.array(&names)?],
        )?;
        let runtime = js.get(&snapshot, "tools")?;
        js.set(d, "runtimeTools", &runtime)?;
        let mut splice = vec![js.get(d, "staticSchemaCount")?, js.number(0.)];
        splice.extend(js.elements(&self.project(&runtime)?)?);
        js.call(&js.get(d, "schemas")?, "splice", &splice)?;
        js.call(&model, "splice", &splice)?;
        js.set(&js.get(d, "request")?, "tools", &model)?;
        js.record(&[
            ("tools", runtime),
            ("references", js.get(&snapshot, "references")?),
            ("requestLimit", self.request_limit(d)?),
        ])
    }
    pub(super) fn maintain(&self, d: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let state = js.get(d, "state")?;
        let arg = |i| args.get(i).cloned().unwrap_or_else(|| js.undefined());
        self.h(
            "performCompaction",
            &[
                js.get(d, "owner")?,
                js.get(&state, "engine")?,
                js.get(d, "invocation")?,
                js.get(d, "compaction")?,
                js.get(&js.get(d, "scope")?, "signal")?,
                js.record(&[
                    ("tools", js.get(d, "schemas")?),
                    ("trigger", arg(0)),
                    ("lifecycle", js.get(&state, "lifecycle")?),
                    ("runId", js.get(d, "runId")?),
                    ("notify", js.opt_get(&js.get(d, "stream")?, "notify")?),
                    ("additionalInstructions", js.get(d, "instructions")?),
                    ("effects", arg(1)),
                ])?,
            ],
        )
    }
    pub(super) fn publish(&self, d: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let p = args.first().cloned().unwrap_or_else(|| js.undefined());
        if !js.is_undefined(&js.get(d, "memoryBinding")?) {
            js.set(&js.get(d, "state")?, "bound", &js.boolean(true))?;
        }
        let stream = js.get(d, "stream")?;
        if !js.is_undefined(&js.get(&p, "toolSourceSnapshots")?) {
            let source = js.opt_get(&stream, "sourceSnapshots")?;
            if !js.nullish(&source) {
                js.invoke(
                    &source,
                    &stream,
                    &[self.h("deepFreeze", &[js.get(&p, "toolSourceSnapshots")?])?],
                )?;
            }
        }
        if self.flag(&p, "eventsReady")? && !js.nullish(&stream) {
            return js.call(&stream, "notify", &[js.get(&p, "events")?, p]);
        }
        Ok(js.undefined())
    }
}
