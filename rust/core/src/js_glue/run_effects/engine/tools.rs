//! Tool issue and resume. A prepared argument is a live capability. Retire it
//! only after the scheduler has committed to the body or the review wave.
use super::{Args, Js, JsResult, Run};
impl<J: Js> Run<J> {
    pub(super) fn executed(&self, [effect, receipt, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let effect = &effect;
        if !crate::js_glue::tool_flow::fatal(j, &receipt)? {
            let result = j.record_static(&[("error", j.get_static(&receipt, "failure")?)])?;
            return j.record_static(&[
                ("kind", j.string("tool")),
                ("id", j.get_object_static(effect, "id")?),
                ("result", result),
            ]);
        }
        j.record_static(&[
            ("kind", j.string("failure")),
            ("id", j.get_object_static(effect, "id")?),
            ("error", j.get_static(&receipt, "error")?),
            ("diagnostic", j.get_static(&receipt, "diagnostic")?),
            ("callId", j.get_static(&j.get_object_static(effect, "call")?, "callId")?),
        ])
    }
    pub(super) fn control_tool(&self, [name, ..]: Args<J>) -> JsResult<J> {
        crate::js_glue::tool_flow::control::tool(self.js, &name)
    }
    fn rewrites(&self, policy: J::Value, context: &J::Value) -> JsResult<J, bool> {
        let j = self.js;
        let result = j.opt_call_labeled(
            &policy,
            ("rewritesArguments", "policy.rewritesArguments"),
            std::slice::from_ref(context),
        )?;
        let explicit = (!j.nullish(&result)).then(|| j.truthy(&result));
        let permission = explicit.is_none() && !j.is_undefined(&j.get_static(&policy, "permission")?);
        Ok(crate::permission::rewrites_arguments(explicit, permission))
    }

    fn may_rewrite(&self, context: &J::Value) -> JsResult<J, bool> {
        let j = self.js;
        let policies = self.direct("policies")?;
        if j.nullish(&policies) {
            return Ok(false);
        }
        // As in Array.some, capture length once but read each present policy at its turn.
        let count = crate::js_glue::descriptor_graph::word(j.numeric(&j.get_static(&policies, "length")?));
        for index in 0..count {
            if let Some(policy) = j.indexed(&policies, index)?
                && self.rewrites(policy, context)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn mode(&self, [context, tool, ..]: Args<J>) -> JsResult<J> {
        let tool = &tool;
        let j = self.js;
        if self.may_rewrite(&context)? {
            return Ok(j.boolean(false));
        }
        let args = j.read_slots(tool, ["tool", "args"])?;
        let mode = self.get("catalogMode")?;
        if !j.nullish(&mode) {
            let value = j.invoke(&mode, &j.undefined(), &args)?;
            if !j.nullish(&value) {
                return Ok(value);
            }
        }
        let [tool, args] = args;
        crate::js_glue::tool_flow::classify(j, [tool, args, j.undefined()])
    }
    pub(super) fn exclusive(&self, [effect, slot, tool, context]: Args<J>) -> JsResult<J> {
        let (effect, context) = (&effect, &context);
        let j = self.js;
        let binding = j.opt_get_static(&self.direct("programHost")?, "binding")?;
        if !j.truthy(&j.opt_get_static(&binding, "openExclusiveProgram")?) {
            return Err(j.error("Error", "Missing program capability"));
        }
        let port = j.parse(j.call_static(&binding, "openExclusiveProgram", &[j.get_static(effect, "id")?])?)?;
        let task = if j.equal(&j.get_static(&port, "kind")?, &j.string("rejected")) {
            let error = j.record_static(&[
                ("code", j.get_static(&port, "code")?),
                ("message", j.get_static(&port, "message")?),
            ])?;
            let result = j.record_static(&[("admitted", j.boolean(false)), ("error", error)])?;
            j.record_static(&[("kind", j.string("result")), ("result", result)])?
        } else {
            let name = j.get_static(&j.get_static(&tool, "tool")?, "name")?;
            j.call_static(&self.field("leases", "names")?, "set", &[slot.clone(), name])?;
            self.connect(effect, port, (&tool, j.undefined()))?;
            self.lease(
                "launchTool",
                &[
                    tool,
                    j.get_static(context, "turn")?,
                    j.get_static(context, "step")?,
                    j.get_static(context, "signal")?,
                ],
            )?
        };
        let task = self.joined(&slot, task)?;
        j.call_static(&self.field("leases", "started")?, "set", &[slot.clone(), task])?;
        self.call("settle", &[effect.clone(), j.array(&[slot])?])
    }
}
