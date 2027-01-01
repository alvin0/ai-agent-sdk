use super::{Js, JsResult, Live, from_ref};
use crate::team::managed_catalog::{self, Surface};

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
            &[self.get("delivery")?, options.clone(), self.plan("observerTimeoutMs")?],
        )?;
        for key in ["reportWorker", "reportWake", "wakeInvocation", "endWake"] {
            self.put(key, js.get_object_static(&observers, key)?)?;
        }
        let observer = self.field("delivery", "observer")?;
        if !js.is_undefined(&observer) {
            self.method("observers", "add", &[observer])?;
        }
        self.put("progress", self.progress_actions()?)?;
        let definition = js.get_object_static(&options, "lead")?;
        let lead = js.invoke(
            &js.get_object_static(&definition, "createSession")?,
            &definition,
            &[self.lead_options(&options)?],
        )?;
        self.put("lead", lead.clone())?;
        self.put(
            "setup",
            super::setup::capture::capture(js, [options, lead, source, self.team.host.clone()])?,
        )?;
        self.put("ignore", js.get_object_static(&self.team.host, "ignore")?)?;
        self.connect()?;
        self.controls()?;
        let actions = self.actions()?;
        let operations = self.surface(&actions)?;
        self.tell_early()?;
        self.expose(owner)?;
        Ok(operations)
    }
    fn connection_callbacks(&self) -> JsResult<J> {
        self.callbacks(
            "connection",
            &[
                ("lookup", |s, a| s.lookup(&s.arg(a, 0))),
                ("closeWorker", Self::close_worker),
                ("cancelSetup", |s, a| {
                    let close = s.start_close(s.arg(a, 0), s.team.js.undefined(), s.arg(a, 1))?;
                    s.closed_in_time(close)
                }),
                ("change", |s, _| {
                    s.notify_change()?;
                    s.empty()
                }),
                ("setupWorker", |s, a| {
                    s.setup_worker(s.arg(a, 0), s.arg(a, 1), s.arg(a, 2))
                }),
                ("callerPort", |s, a| s.caller_transport(&s.arg(a, 0), s.arg(a, 1))),
                ("wakeLimit", |s, _| s.wake_limit()),
                ("beginWake", Self::begin_worker_wake),
                ("endWake", Self::end_worker_wake),
                ("expiredWake", |s, a| {
                    s.publish_wake_error(s.arg(a, 0), [false, true], &s.team.js.undefined())?;
                    s.empty()
                }),
                ("endMember", Self::end_member),
                ("timeline", |s, a| s.timeline(&s.arg(a, 0))),
                ("forget", Self::forget),
                ("dispatch", Self::dispatch),
                ("configure", Self::configure),
            ],
        )
    }
    fn connect(&self) -> JsResult<J, ()> {
        let js = self.team.js;
        let bound = self.host("workerDrives", &[self.state.clone(), self.connection_callbacks()?])?;
        self.put("effects", bound.clone())?;
        let ensure = js.get_static(&bound, "ensure")?;
        self.put("ensureSetup", ensure)?;
        let waits = self.host("controlWaits", from_ref(&self.state))?;
        self.put("steer", js.get_static(&waits, "steer")?)?;
        self.put("waits", waits.clone())?;
        let notify = js.record_static(&[
            ("persistence", js.opt_get_static(&self.get("memory")?, "persistence")?),
            ("timeline", js.get_static(&bound, "timeline")?),
            ("wake", js.get_static(&bound, "wake")?),
            ("awaitSetup", js.get_static(&waits, "waitForSetups")?),
        ])?;
        let engine = self.get("engine")?;
        let team = self.host(
            "teamSessionPorts",
            &[
                engine.clone(),
                js.get_static(&bound, "activate")?,
                js.get_static(&bound, "admit")?,
                self.field("effects", "cancel")?,
                self.field("progress", "perform")?,
                notify,
            ],
        )?;
        self.put("setupPort", js.get_static(&team, "workerSetup")?)?;
        self.put("team", team)?;
        self.put("opened", self.host("runStamp", &[])?)?;
        let id = if self.flag("allocateId")? {
            self.host("systemRandomId", &[])?
        } else {
            self.plan("teamId")?
        };
        self.put("teamId", id.clone())?;
        let limits = self.field("delivery", "delivery")?;
        self.put("wakeLimit", js.opt_get_static(&limits, "operationTimeoutMs")?)?;
        let params = js.record_static(&[
            ("teamId", id),
            ("commands", self.get("team")?),
            ("disposeTimeoutMs", self.field("delivery", "disposeTimeoutMs")?),
            ("wakeLimit", self.get("wakeLimit")?),
            ("wakeInvocation", self.get("wakeInvocation")?),
            ("endWake", self.get("endWake")?),
        ])?;
        self.put(
            "linked",
            self.host(
                "linkedTeamEffects",
                &[engine, js.get_static(&bound, "dispatch")?, params],
            )?,
        )?;
        self.put("leadInstructions", js.string(""))?;
        self.host(
            "attachTeamSession",
            &[self.get("lead")?, js.get_static(&bound, "configure")?],
        )?;
        Ok(())
    }
    fn configure(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let capture = self.configuration(self.arg(args, 0))?;
        let memory = self.get("memory")?;
        let config = if js.is_undefined(&memory) {
            capture
        } else {
            self.host("copyLayers", &[capture, js.get_static(&memory, "config")?])?
        };
        let port = self.method("team", "configure", &[config])?;
        self.put("leadInstructions", js.get_static(&port, "instructions")?)?;
        self.put("allowed", js.get_static(&port, "allowed")?)?;
        self.timeline(&js.get_static(&port, "timeline")?)?;
        Ok(port)
    }
    fn actions(&self) -> JsResult<J> {
        let js = self.team.js;
        let bound = self.callbacks(
            "teamMethods",
            &[
                ("sendMessage", |s, a| s.method("effects", "sendMessage", a)),
                ("dispose", Self::dispose_handle),
                ("members", Self::members),
                ("snapshot", Self::snapshot),
                ("messages", Self::messages),
                ("whenIdle", Self::idle),
                ("subscribe", Self::subscribe),
                ("followup", |s, a| s.method("effects", "followup", a)),
                ("markPending", Self::mark),
                ("wake", Self::wake),
                ("beginWait", Self::ticket),
                ("recordOutcome", Self::record),
                ("detach", Self::detach),
                ("instructionsFor", Self::instructions),
                ("cancel", Self::cancel),
                ("notifySteer", Self::notify_steer),
            ],
        )?;
        let send = js.get_static(&bound, "sendMessage")?;
        self.put("sendMessage", send.clone())?;
        let actions = js.record_static(&[
            ("id", self.get("teamId")?),
            ("dispose", js.get_static(&bound, "dispose")?),
            ("members", js.get_static(&bound, "members")?),
            ("snapshot", js.get_static(&bound, "snapshot")?),
            ("messages", js.get_static(&bound, "messages")?),
            ("whenIdle", js.get_static(&bound, "whenIdle")?),
            ("subscribe", js.get_static(&bound, "subscribe")?),
            ("sendMessage", send),
            ("followup", js.get_static(&bound, "followup")?),
            ("toolsFor", self.field("grants", "toolsFor")?),
            ("markPending", js.get_static(&bound, "markPending")?),
            ("wake", js.get_static(&bound, "wake")?),
            ("beginWait", js.get_static(&bound, "beginWait")?),
            ("recordOutcome", js.get_static(&bound, "recordOutcome")?),
            ("linkAgent", self.field("linked", "linkAgent")?),
            ("attach", self.field("linked", "attach")?),
            ("detach", js.get_static(&bound, "detach")?),
            ("instructionsFor", js.get_static(&bound, "instructionsFor")?),
            ("cancel", js.get_static(&bound, "cancel")?),
            ("notifySteer", js.get_static(&bound, "notifySteer")?),
        ])?;
        self.team.describe(
            actions,
            "dispose:1,members:0,snapshot:0,messages:0,subscribe:1,sendMessage:1,whenIdle:2,followup:4,\
             markPending:2,wake:1,beginWait:2,recordOutcome:0,detach:1,instructionsFor:1,cancel:2,notifySteer:1",
        )
    }
    fn lead_prompt(&self, source: Surface) -> JsResult<J> {
        if source == Surface::Legacy {
            return self.bind(&[], |s, _| {
                s.method("surface", "instructionsFor", &[s.get("leadName")?])
            });
        }
        self.bind(&[], |s, _| s.get("leadInstructions"))
    }
    fn expose(&self, owner: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let lead = self.get("lead")?;
        let name = self.get("leadName")?;
        let options = self.get("options")?;
        let [surface, disclosure] = js.read_slots(&options, ["modelToolSurface", "progressiveToolDisclosure"])?;
        let plan = managed_catalog::disclosure(
            js.equal(&surface, &js.string("legacy")),
            js.equal(&disclosure, &js.boolean(false)),
        );
        let port = js.record_static(&[
            ("eager", js.boolean(plan.eager)),
            ("attach", self.field("linked", "attach")?),
            ("instructionsFor", self.lead_prompt(plan.instructions)?),
            ("toolsFor", self.field("grants", "sessionTools")?),
        ])?;
        if js.truthy(&self.get("callerTeam")?) {
            let caller = self.caller_catalog(&name, "full")?;
            js.set_static(&port, "caller", &caller)?;
        }
        self.host(
            "exposeTeamSessionOptions",
            &[lead.clone(), port, name.clone(), self.get("leadInstructions")?],
        )?;
        let board = self.get("board")?;
        let collaboration = if js.is_undefined(&board) {
            js.undefined()
        } else {
            let methods = js.record_static(&[
                ("board", js.get_static(&board, "board")?),
                ("toolsFor", self.field("grants", "collaborationTools")?),
                ("attach", self.field("linked", "attach")?),
                ("instructionsFor", self.field("surface", "instructionsFor")?),
                ("send", self.bind(&[], Self::collaborate)?),
                ("whenMembersIdle", self.bind(&[], Self::members_idle)?),
                ("whenQuiet", self.field("synthesis", "whenQuiet")?),
            ])?;
            self.team.describe(methods, "send:3,whenMembersIdle:1")?
        };
        let fields = js.record_static(&[
            ("team", self.get("surface")?),
            ("lead", lead),
            ("leadName", name),
            ("collaboration", collaboration),
        ])?;
        js.call_static(&js.global_value("Object")?, "assign", &[owner.clone(), fields])
    }
    pub(super) fn dispatch(&self, args: &[J::Value]) -> JsResult<J> {
        let event = self.arg(args, 0);
        if self.team.js.is_undefined(&self.get("surface")?) {
            // An observer hears about the start of the team when the team exists.
            return self.method("early", "push", &[event]);
        }
        self.tell(&event)?;
        self.empty()
    }
    pub(super) fn tell_early(&self) -> JsResult<J, ()> {
        for event in self.team.js.elements(&self.get("early")?)? {
            self.tell(&event)?;
        }
        Ok(())
    }
    /// Pass an event to every observer. The answer tells which of them failed.
    pub(super) fn tell(&self, event: &J::Value) -> JsResult<J, Vec<J::Value>> {
        let js = self.team.js;
        let own = self.field("delivery", "observer")?;
        let mut failed = Vec::new();
        for listener in self.spread(&self.get("observers")?)? {
            // The team calls the observer of its options as its own method.
            let receiver = if js.equal(&listener, &own) {
                self.get("surface")?
            } else {
                js.undefined()
            };
            let told = js.invoke(&listener, &receiver, from_ref(event));
            failed.push(js.boolean(match told {
                Ok(_) => false,
                Err(error) => {
                    js.caught(error)?;
                    true
                }
            }));
        }
        Ok(failed)
    }
    pub(super) fn event(&self, value: &J::Value) -> JsResult<J> {
        if self.team.js.truthy(&self.field("observers", "size")?) {
            let js = self.team.js;
            let event = self.frozen(value.clone())?;
            let kind = js.text(&js.get_static(&event, "type")?);
            let packet = match kind.as_deref() {
                Some("team-timeline" | "team-progress") => event,
                // Member notifications share a writable envelope across subscribers.
                _ => js.call_static(&js.global_value("Object")?, "assign", &[js.object()?, event])?,
            };
            self.dispatch(from_ref(&packet))?;
        }
        self.empty()
    }
    pub(super) fn timeline(&self, events: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        if !js.nullish(events) && js.truthy(&self.field("observers", "size")?) {
            for event in js.elements(events)? {
                self.event(&event)?;
            }
        }
        self.empty()
    }
}
