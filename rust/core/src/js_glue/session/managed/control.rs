use super::{Js, JsResult, Live, from_ref};
use crate::js_glue::promise::adopt;
use crate::team::host_ports::{Route, route};

impl<J: Js> Live<J> {
    pub(super) fn controls(&self) -> JsResult<J, ()> {
        let js = self.team.js;
        let bound = self.callbacks(
            "controlMethods",
            &[
                ("sender", Self::checked_sender),
                ("control", Self::control),
                ("has", Self::has_slot),
                ("parse", Self::parse_board),
                ("catalog", Self::lead_catalog),
                ("leadControl", Self::lead_control),
            ],
        )?;
        let engine = self.get("engine")?;
        let grants = self.host(
            "controlGrants",
            &[
                engine.clone(),
                js.get_static(&bound, "sender")?,
                self.field("waits", "waitForLocalEffect")?,
                self.field("waits", "publicWaitMember")?,
                js.get_static(&bound, "control")?,
                js.get_static(&bound, "has")?,
                js.get_static(&bound, "parse")?,
            ],
        )?;
        self.put("grants", grants)?;
        let lead = self.get("lead")?;
        let catalog = js.record_static(&[
            ("entries", js.get_static(&bound, "catalog")?),
            ("execute", js.get_static(&bound, "leadControl")?),
            ("allowed", self.get("allowed")?),
            ("progress", self.get("progress")?),
        ])?;
        self.team.map("attached", "set", &[lead.clone(), catalog])?;
        self.put(
            "driveMember",
            js.bind_private(
                &js.get_static(&self.team.host, "driveManagedMember")?,
                &[
                    js.undefined(),
                    lead.clone(),
                    self.field("admission", "observation")?,
                    self.field("grants", "sessionTools")?,
                ],
            )?,
        )?;
        self.connect_synthesis(engine, lead)
    }
    fn checked_sender(&self, a: &[J::Value]) -> JsResult<J> {
        self.signal()?;
        if self.team.js.truthy(&self.arg(a, 1)) {
            return self.get("leadId");
        }
        self.sender(&self.arg(a, 0))
    }
    fn lead_catalog(&self, _: &[J::Value]) -> JsResult<J> {
        if self.terminal()? {
            self.plan("emptyCatalog")
        } else {
            self.method("team", "controlCatalog", &[self.get("leadId")?])
        }
    }
    fn lead_control(&self, a: &[J::Value]) -> JsResult<J> {
        self.control(&[
            self.get("leadId")?,
            self.arg(a, 0),
            self.arg(a, 1),
            self.arg(a, 2),
            self.field("waits", "waitForLocalEffect")?,
        ])
    }
    fn parse_board(&self, _: &[J::Value]) -> JsResult<J> {
        self.team.js.opt_get_static(&self.get("board")?, "parse")
    }
    fn has_slot(&self, a: &[J::Value]) -> JsResult<J> {
        self.method("capabilities", "has", &[self.arg(a, 0)])
    }
    fn connect_synthesis(&self, engine: J::Value, lead: J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        let bound = self.callbacks(
            "synthesisMethods",
            &[
                ("wake", Self::wake_lead),
                ("wakeRun", Self::wake_run),
                ("cancel", Self::cancel_group),
                ("ready", Self::activate),
                ("join", |s, a| s.wait(s.arg(a, 0), s.arg(a, 1))),
                ("wait", Self::wait_group),
                ("publish", |s, a| s.event(&s.arg(a, 0))),
            ],
        )?;
        let wake = js.get_static(&bound, "wake")?;
        self.put("wakeLead", wake.clone())?;
        self.put("publish", self.bind(&[], Self::dispatch)?)?;
        let closed = js.new_instance("AbortController", &[])?;
        let signal = js.get_static(&closed, "signal")?;
        let sinks = js.record_static(&[
            ("closed", signal.clone()),
            ("sender", self.state.clone()),
            ("cancel", js.get_static(&bound, "cancel")?),
            ("cancelLead", self.bind(&[], Self::cancel_lead_through_host)?),
            ("ready", js.get_static(&bound, "ready")?),
            ("forget", self.bind(&[], Self::forget)?),
            ("progress", self.field("progress", "perform")?),
            ("wakeRun", js.get_static(&bound, "wakeRun")?),
            ("wakeLead", wake),
            ("mail", self.bind(&[], |s, a| s.wakes(&s.arg(a, 0)))?),
            ("join", js.get_static(&bound, "join")?),
            ("wait", js.get_static(&bound, "wait")?),
            ("publish", js.get_static(&bound, "publish")?),
        ])?;
        self.put("synthesis", self.host("leadSynthesis", &[engine, lead, sinks])?)?;
        self.put("closedSignal", signal)?;
        self.put("closed", closed)?;
        if self.flag("collaboration")? {
            let board = self.host(
                "teamBoard",
                &[
                    self.field("team", "boardCommand")?,
                    self.stopped()?,
                    self.bind(&[], Self::board_owner)?,
                ],
            )?;
            self.put("board", board)?;
        }
        Ok(())
    }
    fn board_owner(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let id = self.arg(a, 0);
        if js.equal(&id, &self.get("leadId")?) {
            return js.record_static(&[
                ("hooks", self.host("sessionHooks", &[self.get("lead")?])?),
                ("conversationId", self.field("lead", "conversationId")?),
            ]);
        }
        let slot = self.slot(&id)?;
        if js.is_undefined(&slot) {
            return self.failure("closed");
        }
        let worker = js.get_static(&slot, "worker")?;
        let agent = js.get_static(&worker, "agentId")?;
        let conversation = js.get_static(&worker, "conversationId")?;
        let prepared = js.get_static(&slot, "prepared")?;
        let hooks = if js.nullish(&prepared) {
            js.undefined()
        } else {
            js.get_static(&js.get_static(&prepared, "catalog")?, "lifecycle")?
        };
        js.record_static(&[
            ("hooks", hooks),
            ("conversationId", conversation),
            ("agentId", agent),
            ("agentType", self.field("labels", "workerType")?),
        ])
    }
    fn cancel_group(&self, a: &[J::Value]) -> JsResult<J> {
        let ids = self.arg(a, 0);
        let reason = self.arg(a, 1);
        self.task(move |s, job| async move {
            let js = s.team.js;
            let members = js.elements(&ids)?;
            let mut pending = Vec::new();
            for member in &members {
                pending.push(s.cancel_effect(&[member.clone(), reason.clone()])?);
            }
            pending.extend(s.cancel_each(&members, &reason)?);
            let tasks = js.array(&pending)?;
            job.wait_result(Ok(s.all("all", tasks)?)).await?;
            let mut ended = Vec::new();
            for member in &members {
                ended.extend(Some(s.end_member(from_ref(member))?).filter(|end| !js.is_undefined(end)));
            }
            if !ended.is_empty() {
                job.wait_result(Ok(s.all("allSettled", js.array(&ended)?)?)).await?;
            }
            s.empty()
        })
    }
    /// The host's own `cancel` also gets the lead of a stopped run.
    fn cancel_lead_through_host(&self, a: &[J::Value]) -> JsResult<J> {
        if self.cancels_through_host()? {
            self.cancel_through_host(self.get("leadName")?, self.arg(a, 0))
        } else {
            self.empty()
        }
    }
    fn wait_group(&self, a: &[J::Value]) -> JsResult<J> {
        let ids = self.arg(a, 0);
        let signal = self.arg(a, 1);
        self.task(move |s, job| s.do_wait_group(job, ids, signal))
    }
    async fn do_wait_group(self, job: super::Scope<J>, ids: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let mut tasks = Vec::new();
        for id in js.elements(&ids)? {
            let pending = self.pending(&id)?;
            if js.is_undefined(&pending) {
                return self.failure("worker");
            }
            if js.truthy(&self.method("memberEntries", "has", from_ref(&id))?)
                || js.truthy(&self.method("holds", "has", from_ref(&id))?)
            {
                tasks.push(pending);
            }
        }
        // A settled promise cannot wake a second join. Park until a lease changes.
        if tasks.is_empty() && !js.truthy(&self.field("deliveries", "size")?) {
            tasks.push(self.next_change()?);
        }
        let wait = self.wait(self.all("allSettled", js.array(&tasks)?)?, signal.clone())?;
        job.wait_result(Ok(wait)).await?;
        if js.truthy(&self.field("deliveries", "size")?) {
            let wait = self.wait(self.all("allSettled", self.get("deliveries")?)?, signal)?;
            job.wait_result(Ok(wait)).await?;
        }
        self.empty()
    }
    fn sender(&self, name: &J::Value) -> JsResult<J> {
        if self.lead(name)? {
            self.get("leadId")
        } else {
            self.member(name)
        }
    }
    pub(super) fn collaborate(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        adopt(js, || {
            let mut signal = self.arg(a, 3);
            if js.is_undefined(&signal) {
                signal = self.stopped()?;
            }
            self.signal()?;
            let from = self.arg(a, 0);
            let id = self.sender(&from).or_else(|error| {
                js.caught(error)?;
                let text = format!("unknown collaboration member '{}'", js.text(&from).unwrap_or_default());
                Err(js.throw(js.new_instance("Error", &[js.string(&text)])?))
            })?;
            let req = js.record_static(&[("target", self.arg(a, 1)), ("message", self.arg(a, 2))])?;
            let wait = self.field("waits", "waitForLocalEffect")?;
            let start = || self.control(&[id, self.get("mail")?, req.clone(), signal, wait]);
            if self.sends_through_host()? {
                return self.keep_send(&req, start);
            }
            start()
        })
    }
    fn control(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let tool = js.text(&self.arg(a, 1)).unwrap_or_default();
        let action = route(
            &tool,
            [
                self.terminal()?,
                !js.is_undefined(&self.get("memory")?),
                !js.is_undefined(&self.get("board")?),
            ],
        );
        if action == Route::Closed {
            return js.call_static(
                &js.global_value("Promise")?,
                "reject",
                &[js.get_static(&self.stopped()?, "reason")?],
            );
        }
        let scope = self.host("controlScope", &[self.arg(a, 3), self.stopped()?])?;
        let operation = self.execute_control(a, action, js.get_static(&scope, "signal")?)?;
        self.method("controls", "add", from_ref(&operation))?;
        let cleanup = self.bind(&[operation.clone(), scope], |s, a| {
            s.method("controls", "delete", &[s.arg(a, 0)])?;
            s.team.js.call_static(&s.arg(a, 1), "dispose", &[])?;
            s.empty()
        })?;
        js.call_static(&operation, "finally", &[cleanup])
    }
    fn execute_control(&self, a: &[J::Value], action: Route, signal: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let id = self.arg(a, 0);
        let tool = self.arg(a, 1);
        let request = self.arg(a, 2);
        let lead = js.equal(&id, &js.number(0.0));
        match action {
            Route::Store => self.method("memory", "control", &[id, tool, request, signal]),
            Route::Change => {
                let name = if lead {
                    self.get("leadName")?
                } else {
                    js.get_static(&js.get_static(&self.slot(&id)?, "worker")?, "name")?
                };
                self.method(
                    "board",
                    "change",
                    &[
                        name,
                        js.boolean(js.equal(&tool, &js.string("taskCreate"))),
                        request,
                        signal,
                    ],
                )
            }
            _ => {
                let mut wait = self.arg(a, 4);
                if lead {
                    wait = self.method("waits", "interruptibleWait", &[wait])?;
                }
                self.method(
                    "team",
                    "executeControl",
                    &[id, tool, request, signal, wait, self.arg(a, 5)],
                )
            }
        }
    }
    pub(super) fn consolidate(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let summary = self.arg(a, 0);
        let signal = self.arg(a, 1);
        self.task(move |s, job| async move {
            if !s.flag("memory")? {
                return s.failure("memory");
            }
            let parent = if js.nullish(&signal) { s.stopped()? } else { signal };
            let scope = s.host("controlScope", &[parent, s.stopped()?])?;
            let result = async {
                let task = s.method("memory", "consolidate", &[summary, js.get_static(&scope, "signal")?])?;
                job.wait_result(Ok(task)).await
            }
            .await;
            js.call_static(&scope, "dispose", &[])?;
            result?;
            s.empty()
        })
    }
}
