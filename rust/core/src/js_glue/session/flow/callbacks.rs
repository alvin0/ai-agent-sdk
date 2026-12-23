use super::drive::Prepared;
use super::{Flow, Js, JsResult};
use crate::js_glue::run_effects::compact::Compaction;

impl<J: Js> Flow<J> {
    pub(super) fn control(&self, d: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let catalog = js.call_static(&js.get_static(d, "owner")?, "effectiveCatalog", &[])?;
        if js.nullish(&catalog) {
            return Ok(js.undefined());
        }
        js.call_static(
            &catalog,
            "get",
            &[args.first().cloned().unwrap_or_else(|| js.undefined())],
        )
    }
    pub(super) fn around(&self, d: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let engine = js.get_static(&js.get_static(d, "state")?, "engine")?;
        if js.is_undefined(&js.get_static(&engine, "takeDetachedAround")?) {
            return self.fail("continuation");
        }
        js.call_static(
            &engine,
            "takeDetachedAround",
            &[args.first().cloned().unwrap_or_else(|| js.undefined())],
        )
    }
    pub(super) fn source(&self, d: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.call_static(
            &js.get_static(d, "catalog")?,
            "source",
            &[args.first().cloned().unwrap_or_else(|| js.undefined())],
        )
    }
    pub(super) fn catalog(&self, d: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let source = if self.is(&js.get_static(d, "context")?, "programSource", "live")? {
            self.registered(&js.get_static(d, "owner")?)?
        } else {
            js.get_static(d, "tools")?
        };
        let runtime = js.get_static(d, "runtimeTools")?;
        let tools = js.call_static(&source, "concat", std::slice::from_ref(&runtime))?;
        let definition = js.get_static(d, "definition")?;
        let catalog = self.program_catalog(&[
            ("registry", js.get_static(d, "programSource")?),
            ("defined", js.get_static(&definition, "tools")?),
            ("tools", tools.clone()),
            ("runtime", runtime),
            ("count", js.get_static(d, "staticSchemaCount")?),
        ])?;
        js.set_static(d, "catalog", &catalog)?;
        let question = js.get_static(d, "question")?;
        let extra = if js.is_undefined(&question) {
            js.array(&[])?
        } else {
            js.array(&[question])?
        };
        self.project_program(d, catalog, (tools, extra))
    }
    pub(super) fn skills_start(&self, d: &J::Value, _: &[J::Value]) -> JsResult<J> {
        self.h(
            "follow",
            &[self.bind(d, Self::discover)?, self.bind(d, Self::skills_ready)?],
        )
    }
    fn skills_ready(&self, d: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        self.discovered(&js.get_static(d, "state")?)?;
        let request = js.get_static(d, "request")?;
        js.set_static(&request, "system", &self.skill_system(d)?)?;
        if !js.is_undefined(&js.get_static(d, "forced")?) {
            js.set_static(d, "forced", &self.forced(js.get_static(&request, "system")?)?)?;
        }
        js.record_static(&[
            ("forcedSystem", js.get_static(d, "forced")?),
            ("requestLimit", self.request_limit(d)?),
        ])
    }
    fn skill_system(&self, d: &J::Value) -> JsResult<J> {
        let [owner, overlay] = self.js.read_slots(d, ["owner", "overlay"])?;
        self.system(&owner, &self.profile(&owner)?, (overlay, true))
    }
    pub(super) fn tool_sources(&self, d: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let logger = args.first().cloned().unwrap_or_else(|| js.undefined());
        if js.is_undefined(&logger) {
            return self.fail("logger");
        }
        // int32y run-engine-session.ts:582
        let prepare = js.get_static(d, "prepare")?;
        let method = js.get_static(&prepare, "call")?;
        let model = js.get_static(d, "modelTools")?;
        let signal = js.get_static(&js.get_static(d, "scope")?, "signal")?;
        let mut names = Vec::new();
        for tool in js.elements(&model)? {
            names.push(js.get_static(&tool, "name")?);
        }
        let snapshot = js
            .invoke(
                &method,
                &prepare,
                &[js.get_static(d, "configuration")?, signal, logger, js.array(&names)?],
            )
            .or_else(|e| js.member_failure(&method, "prepareToolSources.call", e))?;
        let runtime = js.get_static(&snapshot, "tools")?;
        js.set_static(d, "runtimeTools", &runtime)?;
        let mut splice = vec![js.get_static(d, "staticSchemaCount")?, js.number(0.)];
        splice.extend(js.elements(&self.project(&runtime)?)?);
        js.call_static(&js.get_static(d, "schemas")?, "splice", &splice)?;
        js.call_static(&model, "splice", &splice)?;
        js.set_static(&js.get_static(d, "request")?, "tools", &model)?;
        js.record_static(&[
            ("tools", runtime),
            ("references", js.get_static(&snapshot, "references")?),
            ("requestLimit", self.request_limit(d)?),
        ])
    }
    pub(super) fn maintain(&self, d: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let state = js.get_static(d, "state")?;
        let arg = |i| args.get(i).cloned().unwrap_or_else(|| js.undefined());
        let compaction = Compaction {
            api: self.host.clone(),
            owner: js.get_static(d, "owner")?,
            engine: js.get_static(&state, "engine")?,
            invocation: js.get_static(d, "invocation")?,
            policy: js.get_static(d, "compaction")?,
        };
        let signal = js.get_static(&js.get_static(d, "scope")?, "signal")?;
        let delivery = js.record_static(&[
            ("tools", js.get_static(d, "schemas")?),
            ("trigger", arg(0)),
            ("lifecycle", js.get_static(&state, "lifecycle")?),
            ("runId", js.get_static(d, "runId")?),
            ("notify", js.opt_get_static(&js.get_static(d, "stream")?, "notify")?),
            ("additionalInstructions", js.get_static(d, "instructions")?),
            ("effects", arg(1)),
        ])?;
        compaction.maintain(js, signal, delivery)
    }
    // Choose the packet consumer once per drive. A run with no stream and no
    // memory lease has nothing to do for a packet.
    pub(super) fn publisher(&self, d: &J::Value, frame: &Prepared<J::Value>) -> JsResult<J> {
        let js = self.js;
        let stream = &frame.setup.stream;
        if !js.is_undefined(&frame.extras.binding) {
            self.bind(d, |f, d, args| {
                let [state, stream] = f.js.read_slots(d, ["state", "stream"])?;
                f.js.set_static(&state, "bound", &f.js.boolean(true))?;
                f.publish(&stream, args)
            })
        } else if js.nullish(stream) {
            js.get_static(&self.host, "ignore")
        } else {
            self.bind(stream, Self::publish)
        }
    }
    fn publish(&self, stream: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let p = args.first().cloned().unwrap_or_else(|| js.undefined());
        if !js.is_undefined(&js.get_static(&p, "toolSourceSnapshots")?) {
            let source = js.opt_get_static(stream, "sourceSnapshots")?;
            if !js.nullish(&source) {
                js.invoke(
                    &source,
                    stream,
                    &[self.h("deepFreeze", &[js.get_static(&p, "toolSourceSnapshots")?])?],
                )?;
            }
        }
        if self.flag(&p, "eventsReady")? && !js.nullish(stream) {
            return js.call_static(stream, "notify", &[js.get_static(&p, "events")?, p]);
        }
        Ok(js.undefined())
    }
}
