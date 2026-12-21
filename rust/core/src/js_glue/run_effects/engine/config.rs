//! Session configuration follows the public getter and callback order. Keep
//! repeated owner.options and runtimeLimits reads live across callback calls.
use super::{Js, JsResult, Run};
use crate::js_glue::Type;
impl<J: Js> Run<J> {
    pub(super) fn session_config(&self) -> JsResult<J> {
        let j = self.js;
        let [owner, tools, state] = j.read_slots(&self.state, ["owner", "tools", "state"])?;
        let state = if j.is_undefined(&state) { j.object()? } else { state };
        let args = std::slice::from_ref(&owner);
        let execution = j.get_static(&self.host("sessionProfile", args)?, "execution")?;
        let exec = |key| j.get_static(&execution, key);
        let limits = || j.get_static(&owner, "runtimeLimits");
        let limit = |key| j.get_static(&limits()?, key);

        let [provider, model, memory] =
            j.read_slots(&j.get_static(&owner, "definition")?, ["provider", "model", "memory"])?;
        let mut fields = vec![
            ("provider", provider),
            ("model", model),
            ("mode", j.get_static(&j.get_static(&owner, "definition")?, "mode")?),
            (
                "lifecycle",
                j.opt_get_static(&j.get_static(&state, "lifecycle")?, "metadata")?,
            ),
            ("lifecycleResumed", j.get_static(&state, "resumed")?),
            ("maxTurns", exec("maxTurns")?),
            ("guardLimits", self.host("runGuardLimits", &[limits()?])?),
            ("maxTurnDurationMs", exec("maxTurnDurationMs")?),
            ("finalizeSteps", exec("finalizeSteps")?),
            (
                "userInput",
                if j.is_undefined(&self.host("broker", args)?) {
                    j.undefined()
                } else {
                    j.record_static(&[("timeoutMs", limit("userInputTimeoutMs")?)])?
                },
            ),
            ("maxToolCalls", exec("maxToolCalls")?),
            ("toolBudgetPolicy", limit("onExhausted")?),
            ("maxToolResultBytes", limit("maxToolResultBytes")?),
            ("maxToolDuration", exec("maxToolDuration")?),
            ("maxToolResultTokens", limit("maxToolResultTokens")?),
            ("spillToolOutput", exec("spillToolOutput")?),
            ("maxParallel", exec("maxParallel")?),
            ("tools", self.host("toolRegistrations", std::slice::from_ref(&tools))?),
            ("managedSkillTools", self.host("skills", &[owner.clone(), tools])?),
            (
                "contextSections",
                self.host("contextRegistrations", &[j.get_static(&owner, "contextSections")?])?,
            ),
            ("useToolScheduler", exec("useToolScheduler")?),
        ];
        fields.extend(self.policy_fields(&owner, &execution, memory)?);
        fields.extend([
            ("restoredMemory", j.get_static(&state, "memory")?),
            ("restoredHistory", j.get_static(&state, "history")?),
        ]);
        j.record_static(&fields)
    }
    fn policy_fields(
        &self,
        owner: &J::Value,
        execution: &J::Value,
        memory: J::Value,
    ) -> JsResult<J, Vec<(&'static str, J::Value)>> {
        let j = self.js;
        let args = std::slice::from_ref(owner);
        let option = |key| j.get_static(&j.get_static(owner, "options")?, key);
        let exec = |key| j.get_static(execution, key);
        Ok(vec![
            ("approvalBroker", j.boolean(!j.is_undefined(&option("approvals")?))),
            (
                "toolPolicy",
                self.host("toolPolicyRegistrations", &[option("interceptors")?])?,
            ),
            ("maxTotalTokens", exec("maxTotalTokens")?),
            (
                "usagePolicy",
                if j.is_undefined(&option("usagePolicy")?) {
                    j.undefined()
                } else {
                    j.record_static(&[
                        ("mode", j.get_static(&option("usagePolicy")?, "onMissing")?),
                        (
                            "milliseconds",
                            j.get_static(&option("usagePolicy")?, "estimateTimeoutMs")?,
                        ),
                    ])?
                },
            ),
            (
                "hookTiming",
                self.host("hookTiming", &[j.get_static(owner, "runtimeLimits")?])?,
            ),
            ("hooks", self.host("sessionHooks", args)?),
            (
                "legacyToolErrors",
                j.boolean(!j.is_undefined(&option("toolErrorRendering")?)),
            ),
            (
                "customToolErrors",
                j.boolean(j.type_of(&option("toolErrorRendering")?) == Type::Function),
            ),
            ("automaticCompaction", self.host("maintenance", args)?),
            ("memory", memory),
            ("initializedAt", j.get_static(&self.host("runStamp", &[])?, "at")?),
            ("historyLimits", option("historyLimits")?),
            (
                "keepLatestImages",
                j.opt_get_static(&option("imageRetention")?, "keepLatest")?,
            ),
            ("dropPrunedImages", exec("dropPrunedImages")?),
            ("modelLimits", Self::model_limits(j, owner, execution)?),
        ])
    }
    fn model_limits(j: J, owner: &J::Value, execution: &J::Value) -> JsResult<J> {
        let limit = |key| j.get_static(&j.get_static(owner, "runtimeLimits")?, key);
        j.record_static(&[
            ("maxModelResponseBytes", limit("maxModelResponseBytes")?),
            ("maxModelStreamEvents", limit("maxModelStreamEvents")?),
            (
                "deadlines",
                j.record_static(&[
                    ("totalMs", j.get_static(execution, "modelTimeout")?),
                    ("idleMs", limit("modelIdleTimeoutMs")?),
                ])?,
            ),
        ])
    }
}
