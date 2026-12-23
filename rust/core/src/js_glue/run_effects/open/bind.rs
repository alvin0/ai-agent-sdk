use super::{Js, JsResult, Open, Type};
use crate::js_glue::tool_flow::question;

impl<J: Js> Open<J> {
    fn detached(&self, engine: J::Value) -> JsResult<J> {
        let js = self.js;
        let take = js.entry("takeDetachedAround", |j, [e, id, _]| {
            if !j.truthy(&j.get_static(&e, "takeDetachedAround")?) {
                return Err(j.error("Error", "Missing detached tool continuation binding"));
            }
            j.call_static(&e, "takeDetachedAround", &[id])
        })?;
        js.bind_private(&take, &[js.undefined(), engine])
    }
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
            self.save(
                "ledger",
                self.call(
                    "turnAccounting",
                    &[accounting, js.get_static(&self.option("config")?, "model")?],
                )?,
            )?;
        }
        let slots = js.object()?;
        let set = |key, v| js.set_static(&slots, key, &v);
        for key in ["runId", "traceId", "agentId", "conversationId"] {
            set(key, js.get_static(ids, key)?)?;
        }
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
            let timeout = if ask {
                self.option("userInputTimeoutMs")?
            } else {
                js.undefined()
            };
            let question = question::tool(js, &self.ports, [self.flag("interactive")?, broker.clone(), timeout])?;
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

        Ok((broker, self.bind_policies(slots, engine)?))
    }
    fn bind_policies(&self, slots: &J::Value, engine: J::Value) -> JsResult<J> {
        let js = self.js;
        let set = |key, v| js.set_static(slots, key, &v);
        let policies = self.option("interceptors")?;
        if js.nullish(&policies) {
            return Ok(policies);
        }
        for policy in js.elements(&policies)? {
            if !js.is_undefined(&js.get_static(&policy, "around")?) {
                set("takeDetachedAround", self.detached(engine)?)?;
                break;
            }
        }

        Ok(policies)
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

        for key in ["approvals", "spillStore", "contextSections", "validateOutput"] {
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
