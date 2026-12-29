use super::{Flow, Js, JsResult};
use crate::js_glue::run_effects::compact::Compaction;

impl<J: Js> Flow<J> {
    pub(super) fn control(&self, d: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let caller = js.get_static(d, "caller")?;
        if let Some(tool) = self.caller_tool(&caller, args)? {
            return Ok(tool);
        }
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
            self.h("registeredTools", &[js.get_static(d, "owner")?])?
        } else {
            js.get_static(d, "tools")?
        };
        let runtime = js.get_static(d, "runtimeTools")?;
        let tools = self.program_tools(d, &source, &runtime)?;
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
        self.h("projectProgram", &[d.clone(), catalog, tools, extra])
    }
    fn program_tools(&self, d: &J::Value, source: &J::Value, runtime: &J::Value) -> JsResult<J> {
        let js = self.js;
        let offset = js.get_static(d, "runtimeOffset")?;
        if js.is_undefined(&offset) {
            return js.call_static(source, "concat", std::slice::from_ref(runtime));
        }
        let tools = js.call_static(source, "slice", &[])?;
        let mut args = vec![js.number(-1.), js.number(0.)];
        args.extend(js.elements(runtime)?);
        js.call_static(&tools, "splice", &args)?;
        Ok(tools)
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
            js.set_static(
                d,
                "forced",
                &crate::js_glue::session::without_tools(js, &js.get_static(&request, "system")?)?,
            )?;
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
        let model = js.get_static(d, "modelTools")?;
        let failure = js.get_static(d, "sourceFailure")?;
        if !js.is_undefined(&failure) {
            return Err(js.throw(failure));
        }
        let cached = js.get_static(d, "sourceSnapshot")?;
        let snapshot = if js.is_undefined(&cached) {
            self.source_snapshot(d, logger)?
        } else {
            cached
        };
        let runtime = js.get_static(&snapshot, "tools")?;
        js.set_static(d, "runtimeTools", &runtime)?;
        let mut offset = js.get_static(d, "runtimeOffset")?;
        if js.is_undefined(&offset) {
            offset = js.get_static(d, "staticSchemaCount")?;
        }
        let mut splice = vec![offset, js.number(0.)];
        splice.extend(js.elements(&self.h("projectTools", std::slice::from_ref(&runtime))?)?);
        js.call_static(&js.get_static(d, "schemas")?, "splice", &splice)?;
        js.call_static(&model, "splice", &splice)?;
        js.set_static(&js.get_static(d, "request")?, "tools", &model)?;
        js.record_static(&[
            ("tools", runtime),
            ("references", js.get_static(&snapshot, "references")?),
            ("requestLimit", self.request_limit(d)?),
        ])
    }
    /// What a session learned about the models of its compactions.
    pub(super) fn model_memo(&self, holder: &J::Value) -> JsResult<J> {
        let js = self.js;
        let known = js.get_static(holder, "compactionModels")?;
        if !js.is_undefined(&known) {
            return Ok(known);
        }
        let memo = js.object()?;
        js.set_static(holder, "compactionModels", &memo)?;
        Ok(memo)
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
            memo: self.model_memo(&state)?,
        };
        let signal = js.get_static(&js.get_static(d, "scope")?, "signal")?;
        let delivery = js.record_static(&[
            (
                "tools",
                if js.is_undefined(&arg(2)) {
                    js.get_static(d, "schemas")?
                } else {
                    arg(2)
                },
            ),
            ("trigger", arg(0)),
            ("lifecycle", js.get_static(&state, "lifecycle")?),
            ("runId", js.get_static(d, "runId")?),
            ("notify", js.opt_get_static(&js.get_static(d, "stream")?, "notify")?),
            ("additionalInstructions", js.get_static(d, "instructions")?),
            ("effects", arg(1)),
        ])?;
        compaction.maintain(js, signal, delivery)
    }
    pub(super) fn bind_callbacks(&self, d: &J::Value, slots: &J::Value) -> JsResult<J> {
        let js = self.js;
        let [grant, programs, profile, prepare] = js.read_slots(d, ["grant", "programs", "profile", "prepare"])?;
        let run = js.get_static(&grant, "run")?;
        let programs = !js.is_undefined(&programs);
        let callbacks: [(&str, bool, super::Transition<J>); 5] = [
            ("managedControl", self.flag(&run, "managed")?, Self::control),
            ("captureRequestCatalog", programs, Self::catalog),
            ("discoverSkills", self.flag(&run, "discovery")?, Self::skills_start),
            ("prepareToolSources", !js.is_undefined(&prepare), Self::tool_sources),
            (
                "maintain",
                !self.is(&profile, "compaction", "disabled")?,
                Self::maintain,
            ),
        ];
        for (name, enabled, callback) in callbacks {
            if enabled {
                js.set_static(slots, name, &self.bind(d, callback)?)?;
            }
        }
        if programs {
            let binding = js.get_static(&js.get_static(d, "state")?, "engine")?;
            let host = js.record_static(&[
                ("question", js.get_static(d, "question")?),
                ("binding", binding),
                ("generation", self.h("programGenerations", &[])?),
                ("source", self.bind(d, Self::source)?),
            ])?;
            js.set_static(slots, "programHost", &host)?;
        }
        Ok(js.undefined())
    }
    pub(super) fn capture_sources(&self, d: &J::Value, slots: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if js.truthy(&js.get_static(&js.get_static(&js.get_static(d, "owner")?, "options")?, "spillStore")?) {
            let n = js.numeric(&js.get_static(d, "staticSchemaCount")?).unwrap_or_default();
            // Keep the full static count for the program catalog's control suffix.
            js.set_static(d, "runtimeOffset", &js.number(n - 1.))?;
        }
        if js.truthy(&js.get_static(&js.get_static(d, "state")?, "lifecycle")?)
            || self.flag(&js.get_static(d, "profile")?, "skills")?
        {
            // The logger freezes its correlation. The capability bag contains borrowed host objects.
            let correlation = crate::js_glue::run_effects::root_correlation(js, slots)?;
            let logger = js.call_static(&js.get_static(d, "configuration")?, "logger", &[correlation])?;
            let snapshot = self.source_snapshot(d, logger)?;
            js.set_static(d, "sourceSnapshot", &snapshot)?;
        }
        Ok(())
    }

    fn source_snapshot(&self, d: &J::Value, logger: J::Value) -> JsResult<J> {
        let js = self.js;
        let prepare = js.get_static(d, "prepare")?;
        let method = js.get_static(&prepare, "call")?;
        let model = js.get_static(d, "modelTools")?;
        let signal = js.get_static(&js.get_static(d, "scope")?, "signal")?;
        let mut names = Vec::new();
        for tool in js.elements(&model)? {
            names.push(js.get_static(&tool, "name")?);
        }
        js.invoke(
            &method,
            &prepare,
            &[js.get_static(d, "configuration")?, signal, logger, js.array(&names)?],
        )
        .or_else(|e| js.member_failure(&method, "prepareToolSources.call", e))
    }
}

impl<J: Js> Flow<J> {
    pub(super) fn caller_tool(&self, caller: &J::Value, args: &[J::Value]) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let tools = js.opt_get_static(caller, "tools")?;
        if js.is_undefined(&tools) {
            return Ok(None);
        }
        let name = args.first().cloned().unwrap_or_else(|| js.undefined());
        let tool = self.h("findTool", &[tools, name])?;
        Ok((!js.is_undefined(&tool)).then_some(tool))
    }
}

impl<J: Js> Flow<J> {
    pub(super) fn request_limit(&self, d: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.h(
            "modelRequestLimit",
            &[
                js.get_static(&js.get_static(d, "inputs")?, "maxModelRequestBytes")?,
                js.get_static(d, "request")?,
                js.get_static(d, "forced")?,
            ],
        )
    }
}
