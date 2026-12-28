use super::{Js, JsResult, Open, Type};
use crate::js_glue::tool_flow::question;

impl<J: Js> Open<J> {
    fn fresh_id(&self, value: J::Value) -> JsResult<J> {
        if self.js.nullish(&value) {
            self.call("runTraceId", &[])
        } else {
            Ok(value)
        }
    }
    pub(super) fn ids(&self) -> JsResult<J> {
        let js = self.js;
        let accounting = self.option("accounting")?;
        let trace = self.option("trace")?;
        let ids = if js.is_undefined(&accounting) && js.is_undefined(&trace) {
            self.call("turnIdentity", &[])?
        } else {
            let span = self.call("runSpanId", &[])?;
            let run = self.fresh_id(js.opt_get_static(&accounting, "runId")?)?;
            let trace_id = self.fresh_id(js.opt_get_static(&trace, "traceId")?)?;
            js.record_static(&[("spanId", span), ("runId", run), ("traceId", trace_id)])?
        };
        let invocation = js.opt_get_static(&accounting, "modelInvocation")?;
        let correlation = js.opt_get_static(&invocation, "correlation")?;
        let report = js.opt_get_static(&correlation, "traceId")?;
        let conversation = js.opt_get_static(&trace, "conversationId")?;
        let agent = js.opt_get_static(&trace, "agentId")?;
        js.set_static(
            &ids,
            "reportTraceId",
            &if js.nullish(&report) {
                js.get_static(&ids, "traceId")?
            } else {
                report
            },
        )?;
        js.set_static(
            &ids,
            "conversationId",
            &if js.nullish(&conversation) {
                js.get_static(&ids, "runId")?
            } else {
                conversation
            },
        )?;
        js.set_static(
            &ids,
            "agentId",
            &if js.nullish(&agent) { js.string("agent") } else { agent },
        )?;
        Ok(ids)
    }
    pub(super) fn slots(&self, ids: &J::Value, catalog: &J::Value, hooks: super::Hooks<J::Value>) -> JsResult<J> {
        let js = self.js;
        let logger = self.option("logger")?;
        let accounting = self.option("accounting")?;
        if !js.is_undefined(&accounting) {
            let record = js.get_static(&accounting, "recordModelCall")?;
            if js.type_of(&js.get_static(&accounting, "startOperation")?) != super::Type::Function {
                return Err(js.error("TypeError", "this.options.accounting?.startOperation is not a function"));
            }
            self.save(
                "ledger",
                self.call(
                    "turnAccounting",
                    &[
                        accounting.clone(),
                        js.get_static(&self.option("config")?, "model")?,
                        record,
                    ],
                )?,
            )?;
        }
        let slots = js.object()?;
        let set = |key, v| js.set_static(&slots, key, &v);
        for key in ["traceId", "agentId"] {
            set(key, js.get_static(ids, key)?)?;
        }
        // A callback sees only the ids that the caller gave. A tool may keep its data under them.
        let trace = self.option("trace")?;
        set("runId", js.opt_get_static(&accounting, "runId")?)?;
        set("conversationId", js.opt_get_static(&trace, "conversationId")?)?;
        set("parentSpanId", js.get_static(ids, "spanId")?)?;
        set("inlineStream", self.flag("inline")?)?;
        set("forcedSystem", self.plan("forcedSystem")?)?;
        set(
            "hasNativeTools",
            js.boolean(js.truthy(&js.opt_get_static(&self.option("nativeTools")?, "length")?)),
        )?;
        if !js.is_undefined(&logger) {
            set("logger", self.call("constant", &[logger])?)?;
        }

        let (broker, policies) = self.bind_programs(&slots, catalog)?;
        self.bind_hooks(&slots, hooks, policies)?;
        self.bind_reporting(&slots, broker)?;
        Ok(slots)
    }
    fn bind_programs(&self, slots: &J::Value, catalog: &J::Value) -> JsResult<J, (J::Value, J::Value)> {
        let js = self.js;
        let set = |key, v| js.set_static(slots, key, &v);
        let engine = js.get_static(&self.resources, "engine")?;
        let ask = js.truthy(&self.plan("ask")?);
        let broker = if ask { self.option("userInput")? } else { js.undefined() };
        if !js.is_undefined(&self.plan("programs")?) {
            let question = question::tool(js, &self.ports, [self.flag("interactive")?, broker.clone()])?;
            set(
                "programHost",
                js.record_static(&[
                    ("question", question),
                    ("binding", engine.clone()),
                    ("generation", self.call("programGenerations", &[])?),
                    ("source", js.get_static(catalog, "source")?),
                    ("plainSource", js.get_static(catalog, "plainSource")?),
                ])?,
            )?;
        }
        set(
            "captureRequestCatalog",
            js.get_static(catalog, "captureRequestCatalog")?,
        )?;

        Ok((broker, self.option("interceptors")?))
    }
    fn bind_hooks(&self, slots: &J::Value, hooks: super::Hooks<J::Value>, policies: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let super::Hooks {
            callbacks: hooks,
            identity,
        } = hooks;
        let set = |key, v| js.set_static(slots, key, &v);

        let lifecycle = js.get_static(&self.resources, "lifecycle")?;
        if !js.is_undefined(&lifecycle) {
            set("lifecycle", lifecycle)?;
            set("lifecycleIdentity", identity)?;
        }
        set("hooks", hooks)?;
        set("policies", policies)?;

        for key in [
            "approvals",
            "spillStore",
            "contextSections",
            "validateOutput",
            "finalize",
        ] {
            set(key, self.option(key)?)?;
        }
        set("workTime", self.flag("measure")?)?;
        let trace = self.option("trace")?;
        set(
            "contextScope",
            js.record_static(&[
                ("agentId", js.opt_get_static(&trace, "agentId")?),
                ("conversationId", js.opt_get_static(&trace, "conversationId")?),
            ])?,
        )?;

        Ok(())
    }
    fn bind_reporting(&self, slots: &J::Value, broker: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let set = |key, v| js.set_static(slots, key, &v);
        let rendering = self.option("toolErrorRendering")?;
        if js.type_of(&rendering) == Type::Function {
            set("renderToolError", rendering)?;
        }
        set("publishEvents", js.boolean(true))?;
        set("userInput", broker)?;
        let delta = js.string("text-delta");
        let boundary = if js.truthy(&self.flag("inline")?) {
            let opening = js.record_static(&[("until", delta), ("turns", js.number(20.0))])?;
            if !js.truthy(&self.flag("exact")?) {
                js.set_static(&opening, "initial", &js.number(2.))?;
            }
            js.set_static(&self.resources, "opening", &opening)?;
            opening
        } else {
            delta
        };
        set("firstBoundary", boundary)?;
        set("exactStreamLimit", self.flag("exact")?)?;
        set("requiresReport", self.flag("report")?)?;
        set("modelTeardownMs", self.option("teardownTimeoutMs")?)?;
        set(
            "toolTeardownMs",
            js.opt_get_static(&self.option("bounds")?, "toolTeardownTimeoutMs")?,
        )?;
        Ok(())
    }
}
