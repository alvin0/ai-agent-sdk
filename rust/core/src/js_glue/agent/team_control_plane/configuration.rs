use super::{Js, JsResult, Team};

impl<J: Js> Team<J> {
    pub(super) fn init(&self, options: J::Value, own: J::Value) -> JsResult<J> {
        let js = self.js;
        let options = if js.is_undefined(&options) {
            js.object()?
        } else {
            options
        };
        self.set("ownRemoteTask", own)?;
        for (key, constructor) in [("coordination", "Coordination"), ("results", "Results")] {
            self.set(key, self.construct(constructor, &[])?)?;
        }
        for key in ["waitGuards", "wakeGuards", "listeners"] {
            self.set(key, js.new_instance("Set", &[])?)?;
        }
        let limits = self.init_limits(&options)?;
        let emitter = self.emitter()?;
        self.make_observation(&options, &emitter)?;
        self.register_internals()?;
        for key in ["onEvent", "onAgentEvent"] {
            self.set(key, js.get(&options, key)?)?;
        }
        self.init_roster(&limits, &emitter)?;
        self.init_mailbox(&options, js.get(&limits, "maxMailboxBytes")?)?;
        self.set("work", self.create_work(&emitter)?)?;
        let progress = js.record(&[("signal", js.get(&self.get("work")?, "signal")?), ("emit", emitter)])?;
        self.helper("registerProgressChannel", &[self.instance.clone(), progress])?;
        Ok(js.undefined())
    }

    fn init_limits(&self, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let id = js.get(options, "id")?;
        let id = if js.nullish(&id) {
            self.helper("newTeamId", &[])?
        } else {
            id
        };
        self.set(
            "id",
            self.helper("boundedString", &[id, js.string("team id"), js.number(1024.0)])?,
        )?;
        let limits = js.object()?;
        for (field, default) in [
            ("maxMembers", 8.0),
            ("maxMessageBytes", 64.0 * 1024.0),
            ("maxLinkedResultBytes", 1024.0 * 1024.0),
            ("maxMessages", 10_000.0),
            ("maxMailboxBytes", 64.0 * 1024.0 * 1024.0),
            ("maxMetadataBytes", 8.0 * 1024.0),
        ] {
            let value = self.limit(options, field, default)?;
            js.set(&limits, field, &value)?;
            if matches!(field, "maxMessageBytes" | "maxLinkedResultBytes" | "maxMessages") {
                self.set(field, value)?;
            }
        }
        let timeouts = self.helper("teamTimeouts", &[options.clone(), js.get(&self.hooks, "minimumWait")?])?;
        for key in [
            "disposeTimeoutMs",
            "operationTimeoutMs",
            "observerTimeoutMs",
            "waitTimeoutMs",
            "minWaitTimeoutMs",
        ] {
            self.set(key, js.get(&timeouts, key)?)?;
        }
        Ok(limits)
    }

    fn limit(&self, options: &J::Value, key: &str, default: f64) -> JsResult<J> {
        let js = self.js;
        let value = js.get(options, key)?;
        if js.nullish(&value) {
            return Ok(js.number(default));
        }
        self.helper("positiveInteger", &[value, js.string(key)])
    }

    fn make_observation(&self, options: &J::Value, emitter: &J::Value) -> JsResult<J, ()> {
        let args = [
            self.get("id")?,
            emitter.clone(),
            self.bound(|team, _| team.has_observers())?,
            options.clone(),
            self.instance.clone(),
        ];
        let observation = self.construct("Observation", &args)?;
        self.set("observation", observation.clone())?;
        self.helper("registerTeamObservation", &[self.instance.clone(), observation])?;
        Ok(())
    }

    fn has_observers(&self) -> JsResult<J> {
        let js = self.js;
        let registered = !js.is_undefined(&self.get("onEvent")?)
            || js
                .numeric(&js.get(&self.get("listeners")?, "size")?)
                .unwrap_or_default()
                > 0.0;
        Ok(js.boolean(registered))
    }

    fn register_internals(&self) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        let factory = js.function(move |[instance, _, _]| {
            Self {
                js,
                instance,
                hooks: hooks.clone(),
            }
            .internals()
        })?;
        self.helper("registerTeamInternals", &[self.instance.clone(), factory])
    }

    fn internals(&self) -> JsResult<J> {
        self.callbacks(
            "internals",
            &[
                ("guardWake", |team, [guard, _, _, _]| {
                    team.subscribe_to("wakeGuards", guard)
                }),
                ("guardWait", |team, [guard, _, _, _]| {
                    team.subscribe_to("waitGuards", guard)
                }),
                ("takeResults", Self::take_results),
                ("captureResults", Self::capture_results),
                ("waitForBatch", Self::wait_for_batch),
                ("trackSettlement", |team, [name, completion, _, _]| {
                    team.part("work", "trackSettlement", &[team.local(name)?, completion])
                }),
                ("releaseSlot", |team, [name, _, _, _]| team.release_slot(name)),
                ("resultDelivered", |team, [recipient, member, _, _]| {
                    team.part("results", "isDelivered", &[recipient, member])
                }),
                ("takeReleasedClaims", |team, [name, targets, _, _]| {
                    team.part("results", "takeReleased", &[name, targets])
                }),
            ],
        )
    }

    fn init_roster(&self, limits: &J::Value, emitter: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let host = js.record(&[
            ("id", self.get("id")?),
            ("maxMembers", js.get(limits, "maxMembers")?),
            ("maxMetadataBytes", js.get(limits, "maxMetadataBytes")?),
            ("emit", emitter.clone()),
        ])?;
        self.set("roster", self.construct("Roster", &[host])?)
    }

    fn init_mailbox(&self, options: &J::Value, max_bytes: J::Value) -> JsResult<J, ()> {
        let overflow = self.helper("evictsOldest", &[self.js.get(options, "mailboxOverflow")?])?;
        self.set(
            "mailbox",
            self.construct("Mailbox", &[self.get("maxMessages")?, max_bytes, overflow])?,
        )
    }

    fn create_work(&self, emitter: &J::Value) -> JsResult<J> {
        let js = self.js;
        let options = self.callbacks(
            "work",
            &[
                ("localMembers", |team, _| team.roster_values("locals")),
                ("remoteMembers", |team, _| team.roster_values("remotes")),
                ("cancelMember", |team, [name, reason, _, _]| {
                    team.public("cancel", &[name, reason])
                }),
                ("clear", |team, _| team.clear()),
                ("observeAgentEvent", |team, [member, event, _, _]| {
                    team.observe_agent_event(member, event)
                }),
            ],
        )?;
        for key in ["id", "disposeTimeoutMs", "operationTimeoutMs"] {
            js.set(&options, key, &self.get(key)?)?;
        }
        js.set(&options, "emit", emitter)?;
        self.construct("Work", &[options])
    }

    fn roster_values(&self, field: &str) -> JsResult<J> {
        let members = self.js.get(&self.get("roster")?, field)?;
        self.js.call(&members, "values", &[])
    }

    pub(super) fn emitter(&self) -> JsResult<J> {
        self.bound(|team, [event, _, _, _]| team.emit(event))
    }
}
