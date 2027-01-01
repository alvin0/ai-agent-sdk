use super::{Js, JsResult, Live, from_ref};
use crate::js_glue::Type;
use crate::run_engine::resident::{DelegationMode, ModelToolSurface, WorkerTeamTools, WriteScopePolicy};
impl<J: Js> Live<J> {
    pub(super) fn lead_options(&self, options: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let lead = js.get_static(options, "leadSessionOptions")?;
        let common = js.get_static(options, "lifecycleHooks")?;
        let local = js.opt_get_static(&lead, "lifecycleHooks")?;
        let hooks = super::setup::hooks::member_hooks(js, &self.plan("hooks")?, [common, local])?;
        let registry = js.record_static(&[("registry", js.get_static(options, "registry")?)])?;
        let sources = js.record_static(&[("options", lead), ("hooks", hooks), ("registry", registry)])?;
        let options = self.host("leadLayers", &[self.plan("leadLayers")?, sources])?;
        super::setup::hooks::turn_hooks(js, options, true)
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
    pub(super) fn bind_stores(&self, session: &J::Value, config: &J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        let options = js.get_static(session, "options")?;
        let memory = js.get_static(&options, "memory")?;
        if js.truthy(&memory) && js.truthy(&self.host("callerMemory", from_ref(&memory))?) {
            let id = crate::js_glue::caller_store::team(js, &self.get("engine")?, memory)?;
            js.set_static(config, "callerMemory", &id)?;
        }
        let history = js.get_static(&options, "history")?;
        if !js.is_undefined(&history) && js.truthy(&self.host("callerJournal", from_ref(&history))?) {
            let entries = js.call_static(&history, "entries", &[])?;
            let saved = js.record_static(&[("version", js.number(1.0)), ("entries", entries)])?;
            let id = crate::js_glue::caller_store::team(js, &self.get("engine")?, history)?;
            js.set_static(config, "callerHistory", &id)?;
            js.set_static(config, "restoredHistory", &saved)?;
        }
        Ok(())
    }
    pub(super) fn configuration(&self, config: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let slots = [
            "options",
            "binding",
            "admission",
            "delivery",
            "lead",
            "opened",
            "teamId",
            "leadName",
        ];
        let [options, plan, admission, delivery, session, opened, team, name] = js.read_slots(&self.state, slots)?;
        self.bind_stores(&session, &config)?;
        let [factory, inherit, check] =
            js.read_slots(&admission, ["hasSetup", "workerUsesLeadTools", "checkInheritedTools"])?;
        let [mode, bytes] = js.read_slots(&delivery, ["delivery", "messageByteLimit"])?;
        let [custom, access] = js.read_slots(&plan, ["customDelivery", "access"])?;
        let lead = js.get_static(&options, "leadSessionOptions")?;
        let header = js.record_static(&[
            ("liveSettlement", js.boolean(true)),
            ("workerFactoryEffects", factory),
            ("delivery", mode),
            ("messageByteLimit", bytes),
            ("identitySeed", self.host("runTraceId", &[])?),
            ("openedAt", opened),
            ("leadConversationId", js.get_static(&session, "conversationId")?),
            ("leadOnlyTools", js.get_static(&options, "leadOnlyTools")?),
            ("leadDescription", js.get_static(&options, "leadDescription")?),
            ("collaboration", self.collaboration_config(&options, &lead)?),
            (
                "customDelivery",
                if js.truthy(&custom) {
                    js.boolean(true)
                } else {
                    js.undefined()
                },
            ),
            ("teamId", team),
            ("leadName", name),
        ])?;
        let limits = self.host("workerLimits", from_ref(&options))?;
        let guards = if js.truthy(&check) {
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
        let tail = self.configuration_tail(&options, &plan)?;
        self.host("copyLayers", &[header, limits, worker, access, tail])
    }
    fn worker_tools(&self, tools: J::Value) -> J::Value {
        let js = self.team.js;
        if js.nullish(&tools) {
            return js.undefined();
        }
        match WorkerTeamTools::from_name(js.text(&tools).as_deref().unwrap_or_default()) {
            WorkerTeamTools::Full => js.string("full"),
            _ => tools,
        }
    }

    fn configuration_tail(&self, options: &J::Value, plan: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let [tools, progress] = js.read_slots(plan, ["workerTools", "progress"])?;
        let option = |key| {
            js.get_static(options, key)
                .map(|value| if js.nullish(&value) { js.undefined() } else { value })
        };
        let limits = option("progressUpdates")?;
        let choice = |value, allowed: fn(&str) -> bool| {
            if js.text(&value).is_some_and(|text| allowed(text.as_str())) {
                value
            } else {
                js.undefined()
            }
        };
        let mode = option("delegationMode")?;
        let context = option("defaultSpawnContext")?;
        if !js.is_undefined(&mode) {
            DelegationMode::from_name(js.text(&mode).as_deref().unwrap_or_default())
                .map_err(|message| js.error("TypeError", message))?;
        }
        js.record_static(&[
            ("roles", option("roles")?),
            ("delegationMode", mode),
            ("requireWorkerText", option("requireWorkerText")?),
            ("defaultSpawnContext", context),
            ("workerTools", self.worker_tools(tools)),
            (
                "modelToolSurface",
                choice(option("modelToolSurface")?, |name| {
                    ModelToolSurface::from_name(name).is_some()
                }),
            ),
            (
                "progressLimits",
                if js.truthy(&progress) && js.type_of(&limits) == Type::Object {
                    limits
                } else {
                    js.undefined()
                },
            ),
            (
                "observeProgress",
                js.boolean(!js.equal(&self.field("observers", "size")?, &js.number(0.))),
            ),
            (
                "writeScopePolicy",
                choice(option("writeScopePolicy")?, |name| {
                    WriteScopePolicy::from_name(name).is_some()
                }),
            ),
        ])
    }
}
