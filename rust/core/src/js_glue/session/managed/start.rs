use super::{Js, JsResult, Live, from_ref};

impl<J: Js> Live<J> {
    pub(super) fn initialize(
        &self,
        owner: &J::Value,
        source: J::Value,
        (captured, engine): (&J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.team.js;
        let options = js.get_object_static(captured, "options")?;
        self.put("options", options.clone())?;
        self.put("admission", js.get_object_static(captured, "admission")?)?;
        self.put(
            "labels",
            js.get_object_static(&self.host("queueBindings", &[])?, "facade")?,
        )?;
        let engine = js.construct(&engine, &[])?;
        self.put("engine", engine.clone())?;
        let [memory, board] = js.read_slots(&options, ["memory", "messageBoard"])?;
        if self.flag("store")? {
            self.put("memory", self.host("memoryHost", &[engine.clone(), memory, board])?)?;
        }
        let observers = self.host(
            "teamObservers",
            &[self.get("delivery")?, options.clone(), self.plan("observers")?],
        )?;
        self.put("reportWorker", js.get_object_static(&observers, "reportWorker")?)?;
        self.put(
            "leadInvocation",
            js.call_static(
                &js.get_object_static(&observers, "leadInvocation")?,
                "bind",
                &[js.undefined(), self.get("leadName")?],
            )?,
        )?;
        self.put("effects", self.host("teamMemberEffects", &[])?)?;
        let observer = self.field("delivery", "observer")?;
        if !js.is_undefined(&observer) {
            self.method("observers", "add", &[observer])?;
        }
        self.put(
            "progress",
            self.host("teamProgressEffects", &[engine, self.get("observers")?])?,
        )?;
        let definition = js.get_object_static(&options, "lead")?;
        let lead = js.invoke(
            &js.get_object_static(&definition, "createSession")?,
            &definition,
            &[self.host("leadSessionOptions", &[options.clone(), self.get("binding")?])?],
        )?;
        self.put("lead", lead.clone())?;
        self.put("setup", self.host("captureWorkerSetup", &[options, lead, source])?)?;
        self.put("ignore", js.get_object_static(&self.team.host, "ignore")?)?;
        self.connect()?;
        self.controls()?;
        let actions = self.actions()?;
        let operations = self.surface(&actions)?;
        self.expose(owner)?;
        Ok(operations)
    }
    fn connect(&self) -> JsResult<J, ()> {
        let js = self.team.js;
        let ensure = self.bind(&[], Self::ensure)?;
        let waits = self.host("teamWaits", &[ensure, self.get("pendingFor")?, self.get("nameOf")?])?;
        self.put("steer", js.get(&waits, "steer")?)?;
        self.put("waits", waits.clone())?;
        let notify = js.record(&[
            ("persistence", js.opt_get(&self.get("memory")?, "persistence")?),
            ("timeline", self.bind(&[], |s, a| s.timeline(&s.arg(a, 0)))?),
            ("wake", self.bind(&[], |s, a| s.wakes(&s.arg(a, 0)))?),
            ("awaitSetup", js.get(&waits, "waitForSetups")?),
        ])?;
        let engine = self.get("engine")?;
        let team = self.host(
            "teamSessionPorts",
            &[
                engine.clone(),
                self.bind(&[], Self::activate)?,
                self.bind(&[], Self::admit_port)?,
                self.field("effects", "cancel")?,
                self.field("progress", "perform")?,
                notify,
            ],
        )?;
        self.put(
            "setupPort",
            self.host(
                "setupPort",
                &[
                    js.get(&team, "workerSetup")?,
                    self.get("setup")?,
                    self.get("reportWorker")?,
                ],
            )?,
        )?;
        self.put("team", team)?;
        self.put("opened", self.host("runStamp", &[])?)?;
        let id = if self.flag("allocateId")? {
            self.host("systemRandomId", &[])?
        } else {
            self.plan("teamId")?
        };
        self.put("teamId", id.clone())?;
        let params = js.record(&[
            ("teamId", id),
            ("disposeTimeoutMs", self.field("delivery", "disposeTimeoutMs")?),
        ])?;
        self.put(
            "linked",
            self.host("linkedTeamEffects", &[engine, self.bind(&[], Self::dispatch)?, params])?,
        )?;
        self.put("leadInstructions", js.string(""))?;
        self.host(
            "attachTeamSession",
            &[self.get("lead")?, self.bind(&[], Self::configure)?],
        )?;
        Ok(())
    }
    fn configure(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let capture = self.host(
            "captureTeamConfiguration",
            &[
                self.get("options")?,
                self.get("delivery")?,
                self.get("opened")?,
                self.get("lead")?,
                self.arg(args, 0),
                self.get("teamId")?,
                self.get("leadName")?,
                self.plan("customDelivery")?,
                self.get("observers")?,
                self.get("admission")?,
                self.get("binding")?,
                self.field("setup", "guards")?,
            ],
        )?;
        let memory = self.get("memory")?;
        let config = if js.is_undefined(&memory) {
            capture
        } else {
            self.host("copyLayers", &[capture, js.get(&memory, "config")?])?
        };
        let port = self.method("team", "configure", &[config])?;
        self.put("leadInstructions", js.get(&port, "instructions")?)?;
        self.put("allowed", js.get(&port, "allowed")?)?;
        Ok(port)
    }
    fn actions(&self) -> JsResult<J> {
        let js = self.team.js;
        let send = self.bind(&[], Self::send)?;
        self.put("sendMessage", send.clone())?;
        let actions = js.record(&[
            ("id", self.get("teamId")?),
            ("dispose", self.bind(&[], Self::dispose)?),
            ("members", self.bind(&[], Self::members)?),
            ("snapshot", self.bind(&[], Self::snapshot)?),
            ("messages", self.bind(&[], Self::messages)?),
            ("whenIdle", self.bind(&[], Self::idle)?),
            ("subscribe", self.bind(&[], Self::subscribe)?),
            ("sendMessage", send),
            ("followup", self.bind(&[], Self::followup)?),
            ("toolsFor", self.field("grants", "toolsFor")?),
            ("markPending", self.bind(&[], Self::mark)?),
            ("wake", self.bind(&[], Self::wake)?),
            ("beginWait", self.bind(&[], Self::ticket)?),
            ("recordOutcome", self.bind(&[], Self::record)?),
            ("linkAgent", self.field("linked", "linkAgent")?),
            ("attach", self.field("linked", "attach")?),
            ("detach", self.bind(&[], Self::detach)?),
            ("instructionsFor", self.bind(&[], Self::instructions)?),
            ("cancel", self.bind(&[], Self::cancel)?),
        ])?;
        self.host("publicMethods", &[actions])
    }
    fn expose(&self, owner: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let lead = self.get("lead")?;
        let name = self.get("leadName")?;
        let port = js.record(&[
            ("attach", self.field("linked", "attach")?),
            ("instructionsFor", self.field("surface", "instructionsFor")?),
            ("toolsFor", self.field("grants", "sessionTools")?),
        ])?;
        self.host(
            "exposeTeamSessionOptions",
            &[lead.clone(), port, name.clone(), self.get("leadInstructions")?],
        )?;
        let board = self.get("board")?;
        let collaboration = if js.is_undefined(&board) {
            js.undefined()
        } else {
            let methods = js.record(&[
                ("board", js.get(&board, "board")?),
                ("toolsFor", self.field("grants", "collaborationTools")?),
                ("attach", self.field("linked", "attach")?),
                ("instructionsFor", self.field("surface", "instructionsFor")?),
                ("send", self.bind(&[], Self::collaborate)?),
                ("whenMembersIdle", self.bind(&[], Self::members_idle)?),
                ("whenQuiet", self.field("synthesis", "whenQuiet")?),
            ])?;
            self.host("collaborationMethods", &[methods])?
        };
        let fields = js.record(&[
            ("team", self.get("surface")?),
            ("lead", lead),
            ("leadName", name),
            ("collaboration", collaboration),
        ])?;
        js.call(&js.global_value("Object")?, "assign", &[owner.clone(), fields])
    }
    pub(super) fn dispatch(&self, args: &[J::Value]) -> JsResult<J> {
        self.call("notify", &[self.arg(args, 0), self.get("ignore")?])
    }
    pub(super) fn event(&self, value: &J::Value) -> JsResult<J> {
        if self.team.js.truthy(&self.field("observers", "size")?) {
            self.dispatch(from_ref(&self.frozen(value.clone())?))?;
        }
        self.empty()
    }
    pub(super) fn timeline(&self, events: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        if !js.nullish(events) && js.truthy(&self.field("observers", "size")?) {
            self.call("notifyGroup", &[events.clone(), self.get("ignore")?])?;
        }
        self.empty()
    }
}
