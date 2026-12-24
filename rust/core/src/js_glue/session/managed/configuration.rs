use super::{Js, JsResult, Live, from_ref};
use crate::js_glue::Type;
impl<J: Js> Live<J> {
    pub(super) fn lead_options(&self, options: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let lead = js.get_static(options, "leadSessionOptions")?;
        let common = js.get_static(options, "lifecycleHooks")?;
        let local = js.opt_get_static(&lead, "lifecycleHooks")?;
        let hooks = super::setup::hooks::member_hooks(js, &self.plan("hooks")?, [common, local])?;
        let registry = js.record_static(&[("registry", js.get_static(options, "registry")?)])?;
        let sources = js.record_static(&[("options", lead), ("hooks", hooks), ("registry", registry)])?;
        self.host("leadLayers", &[self.plan("leadLayers")?, sources])
    }
    fn collaboration_config(&self, options: &J::Value, lead: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        if !self.flag("collaboration")? {
            return self.empty();
        }
        let shared = self.host("copyLayers", &[js.get_static(options, "collaboration")?])?;
        let timers = js.record_static(&[
            ("workerTimeoutMs", js.get_static(options, "workerTimeoutMs")?),
            (
                "leadHookTimeoutMs",
                js.opt_get_static(&js.opt_get_static(lead, "runtimeLimits")?, "hookTimeoutMs")?,
            ),
        ])?;
        self.host("copyLayers", &[shared, timers])
    }
    pub(super) fn configuration(&self, config: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let options = self.get("options")?;
        let lead = js.get_static(&options, "leadSessionOptions")?;
        let header = js.record_static(&[
            ("liveSettlement", js.boolean(true)),
            ("delivery", self.field("delivery", "delivery")?),
            ("messageByteLimit", self.field("delivery", "messageByteLimit")?),
            ("identitySeed", self.host("runTraceId", &[])?),
            ("openedAt", self.get("opened")?),
            ("leadConversationId", self.field("lead", "conversationId")?),
            ("leadOnlyTools", js.get_static(&options, "leadOnlyTools")?),
            ("leadDescription", js.get_static(&options, "leadDescription")?),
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
                &[js.get_static(&options, "workerSessionOptions")?],
            )?
        } else {
            js.undefined()
        };
        let worker = js.record_static(&[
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
        let option = |key| {
            js.get_static(options, key)
                .map(|value| if js.nullish(&value) { js.undefined() } else { value })
        };
        let limits = option("progressUpdates")?;
        js.record_static(&[
            ("roles", option("roles")?),
            ("delegationMode", option("delegationMode")?),
            ("requireWorkerText", option("requireWorkerText")?),
            ("defaultSpawnContext", option("defaultSpawnContext")?),
            ("workerTools", if js.nullish(&tools) { js.undefined() } else { tools }),
            ("modelToolSurface", js.get_static(options, "modelToolSurface")?),
            (
                "progressLimits",
                if self.flag("progress")? && js.type_of(&limits) == Type::Object {
                    limits
                } else {
                    js.undefined()
                },
            ),
            (
                "observeProgress",
                js.boolean(!js.equal(&self.field("observers", "size")?, &js.number(0.))),
            ),
            ("writeScopePolicy", option("writeScopePolicy")?),
        ])
    }
}
