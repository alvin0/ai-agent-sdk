use super::{Js, JsResult, Live, from_ref};
impl<J: Js> Live<J> {
    pub(super) fn lead_options(&self, options: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let lead = js.get(options, "leadSessionOptions")?;
        let hooks = self.host(
            "memberHooks",
            &[
                self.plan("hooks")?,
                js.get(options, "lifecycleHooks")?,
                js.opt_get(&lead, "lifecycleHooks")?,
            ],
        )?;
        let registry = js.record(&[("registry", js.get(options, "registry")?)])?;
        let sources = js.record(&[("options", lead), ("hooks", hooks), ("registry", registry)])?;
        self.host("leadLayers", &[self.plan("leadLayers")?, sources])
    }
    fn collaboration_config(&self, options: &J::Value, lead: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        if !self.flag("collaboration")? {
            return self.empty();
        }
        let shared = self.host("copyLayers", &[js.get(options, "collaboration")?])?;
        let timers = js.record(&[
            ("workerTimeoutMs", js.get(options, "workerTimeoutMs")?),
            (
                "leadHookTimeoutMs",
                js.opt_get(&js.opt_get(lead, "runtimeLimits")?, "hookTimeoutMs")?,
            ),
        ])?;
        self.host("copyLayers", &[shared, timers])
    }
    pub(super) fn configuration(&self, config: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let options = self.get("options")?;
        let lead = js.get(&options, "leadSessionOptions")?;
        let header = js.record_static(&[
            ("liveSettlement", js.boolean(true)),
            ("delivery", self.field("delivery", "delivery")?),
            ("messageByteLimit", self.field("delivery", "messageByteLimit")?),
            ("identitySeed", self.host("runTraceId", &[])?),
            ("openedAt", self.get("opened")?),
            ("leadConversationId", self.field("lead", "conversationId")?),
            ("leadOnlyTools", js.get(&options, "leadOnlyTools")?),
            ("leadDescription", js.get(&options, "leadDescription")?),
            ("collaboration", self.collaboration_config(&options, &lead)?),
            (
                "customDelivery",
                if self.flag("customDelivery")? {
                    js.boolean(true)
                } else {
                    js.undefined()
                },
            ),
            ("teamId", self.get("teamId")?),
            ("leadName", self.get("leadName")?),
        ])?;
        let limits = self.host("workerLimits", from_ref(&options))?;
        let inherit = self.field("admission", "workerUsesLeadTools")?;
        let guards = if js.truthy(&inherit) {
            js.invoke(
                &self.field("setup", "guards")?,
                &js.undefined(),
                &[js.get(&options, "workerSessionOptions")?],
            )?
        } else {
            js.undefined()
        };
        let worker = js.record(&[
            ("lead", config),
            ("workerUsesLeadTools", inherit),
            ("missingWorkerGuards", guards),
        ])?;
        let access = self.plan("access")?;
        let tail = self.configuration_tail(&options)?;
        self.host("copyLayers", &[header, limits, worker, access, tail])
    }
    fn configuration_tail(&self, options: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let tools = self.plan("workerTools")?;
        js.record_static(&[
            ("roles", js.get(options, "roles")?),
            ("delegationMode", js.get(options, "delegationMode")?),
            ("requireWorkerText", js.get(options, "requireWorkerText")?),
            ("defaultSpawnContext", js.get(options, "defaultSpawnContext")?),
            ("workerTools", if js.nullish(&tools) { js.undefined() } else { tools }),
            ("modelToolSurface", js.get(options, "modelToolSurface")?),
            (
                "progressLimits",
                if self.flag("progress")? {
                    js.get(options, "progressUpdates")?
                } else {
                    js.undefined()
                },
            ),
            (
                "observeProgress",
                js.boolean(!js.equal(&self.field("observers", "size")?, &js.number(0.))),
            ),
            ("writeScopePolicy", js.get(options, "writeScopePolicy")?),
        ])
    }
}
