use super::{Js, JsResult, Live};

impl<J: Js> Live<J> {
    pub(super) fn surface(&self, actions: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let live = self;
        let binding = live.get("binding")?;
        let lease = js.get_static(&binding, "surface")?;
        let shared = live.get("shared")?;
        let object = js.global_value("Object")?;
        let surface = if js.nullish(&shared) {
            let proto = js.get_static(&js.get_static(&live.team.host, "AgentTeam")?, "prototype")?;
            let instance = js.call_static(&object, "create", &[proto])?;
            js.call_static(&object, "assign", &[instance, actions.clone()])?
        } else {
            shared
        };
        if js.equal(&lease, &js.string("install")) {
            live.team.install_receiver(&surface, actions)?;
        } else {
            let previous = live.get("previous")?;
            if !js.is_undefined(&previous) {
                live.rebind(&surface, actions, &previous)?;
            }
            live.team
                .map("ownedActions", "set", &[surface.clone(), actions.clone()])?;
        }
        if js.equal(&lease, &js.string("create")) {
            let limit = js.record_static(&[("value", js.get_static(&binding, "limit")?)])?;
            js.call_static(
                &object,
                "defineProperty",
                &[surface.clone(), js.string("messageByteLimit"), limit],
            )?;
        }
        self.host("ownMethods", &[self.state.clone(), surface.clone(), binding])?;
        let snapshot = self.public_methods(&surface, actions)?;
        let base = js.record_static(&[("snapshot", snapshot), ("live", self.state.clone())])?;
        let commands = self.callbacks(
            "commands",
            &[
                ("dispose", Self::dispose),
                ("closeWorker", Self::close_worker),
                ("consolidateMemory", Self::consolidate),
                ("whenQuiet", Self::quiet),
                ("run", Self::run),
                ("workers", Self::workers),
                ("steer", Self::steer),
                ("progressUpdates", Self::progress),
                ("stopProgressUpdates", Self::stop),
                ("removeWorker", Self::remove),
            ],
        )?;
        self.host("copyLayers", &[base, commands])
    }
}

impl<J: Js> Live<J> {
    fn rebind(&self, surface: &J::Value, actions: &J::Value, previous: &J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        let keys = js.call_static(&js.global_value("Object")?, "keys", std::slice::from_ref(actions))?;
        let reflect = js.global_value("Reflect")?;
        let mut owned = Vec::new();
        for key in js.elements(&keys)? {
            let current = js.call_static(&reflect, "get", &[surface.clone(), key.clone()])?;
            let old = js.call_static(&reflect, "get", &[previous.clone(), key.clone()])?;
            if js.equal(&current, &old) {
                owned.push(key);
            }
        }
        for key in owned {
            let value = js.call_static(&reflect, "get", &[actions.clone(), key.clone()])?;
            js.call_static(&reflect, "set", &[surface.clone(), key, value])?;
        }
        Ok(())
    }
    fn view(&self, key: &'static str) -> JsResult<J> {
        let js = self.team.js;
        let terminal = self.get("terminal")?;
        let packet = if !js.is_undefined(&terminal) {
            match key {
                "workersView" => js.get_static(&terminal, "workers")?,
                "messagesView" => js.get_static(&js.get_static(&terminal, "views")?, "messages")?,
                _ => js.get_static(&js.get_static(&terminal, "views")?, "members")?,
            }
        } else {
            match key {
                "workersView" => self.method("team", "workers", &[])?,
                "messagesView" => self.method("team", "mailboxView", &[])?,
                _ => self.method("engine", "membersView", &[self.method("linked", "activity", &[])?])?,
            }
        };
        if key == "membersView" && !js.is_undefined(&self.get("userPending")?) {
            let rows = js.parse(packet)?;
            self.pending_view(&rows)?;
            return self.team.host("freezePacket", &[rows]);
        }
        self.team.host(key, &[packet])
    }
    fn workers(&self, _: &[J::Value]) -> JsResult<J> {
        self.view("workersView")
    }
    pub(super) fn members(&self, _: &[J::Value]) -> JsResult<J> {
        self.view("membersView")
    }
    pub(super) fn messages(&self, _: &[J::Value]) -> JsResult<J> {
        self.view("messagesView")
    }
    pub(super) fn snapshot(&self, _: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let stamp = self.team.host("runStamp", &[])?;
        let terminal = self.get("terminal")?;
        if js.is_undefined(&terminal) {
            let packet = self.method("team", "timelineSnapshot", &[stamp])?;
            let view = js.parse(packet)?;
            if !js.is_undefined(&self.get("userPending")?) {
                self.pending_view(&js.get_static(&view, "members")?)?;
            }
            return self.team.host("freezePacket", &[view]);
        }
        self.team.host(
            "timelineView",
            &[
                js.get_static(&js.get_static(&terminal, "views")?, "timeline")?,
                js.get_static(&terminal, "rejection")?,
                self.get("opened")?,
                stamp,
            ],
        )
    }
    fn progress(&self, _: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let value = js.opt_get_static(&self.get("terminal")?, "progress")?;
        if js.nullish(&value) {
            self.method("progress", "view", &[])
        } else {
            Ok(value)
        }
    }
    fn stop(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let action = self.team.host(
            "agentPolicy",
            &[
                js.string("teamPortFacadeStop"),
                js.record_static(&[("reason", self.arg(args, 0))])?,
            ],
        )?;
        if js.is_undefined(&self.get("terminal")?) {
            self.method("progress", "stop", &[action])?;
        }
        Ok(js.undefined())
    }
    fn remove(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let name = self.arg(args, 0);
        let slot = self.lookup(&name)?;
        let member = js.get_static(&slot, "member")?;
        use crate::team::host_ports::routing::{self, Remove};
        for step in routing::remove(js.truthy(&js.get_static(&slot, "active")?)) {
            let args = std::slice::from_ref(&member);
            match step {
                Remove::Running => {
                    self.team.host(
                        "agentPolicy",
                        &[
                            js.string("teamPortFacadeError"),
                            js.array(&[js.string("running"), name.clone()])?,
                        ],
                    )?;
                }
                Remove::Detach => {
                    self.method("team", "detachWorker", args)?;
                }
                Remove::Forget => {
                    self.forget(args)?;
                }
                Remove::Unregister => {
                    self.method("team", "remove", args)?;
                }
            }
        }
        Ok(js.undefined())
    }
}

impl<J: Js> super::Team<J> {
    pub(super) fn receiver_options(&self, team: &J::Value) -> JsResult<J> {
        let config = self.map("pending", "get", std::slice::from_ref(team))?;
        if self.js.is_undefined(&config) {
            Ok(config)
        } else {
            self.host("teamDeliveryConfig", &[config])
        }
    }
    pub(super) fn install_receiver(&self, team: &J::Value, actions: &J::Value) -> JsResult<J> {
        let js = self.js;
        let key = std::slice::from_ref(team);
        let sessions = self.map("attachments", "get", key)?;
        if !js.is_undefined(&sessions) {
            self.check_lead(team)?;
            self.migrate(&sessions, actions)?;
            self.map("attachments", "delete", key)?;
        }
        self.map("pending", "delete", key)?;
        self.map("receivers", "set", &[team.clone(), actions.clone()])
    }
    fn check_lead(&self, team: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let roster = js.get_static(team, "roster")?;
        let members = js.elements(&js.call_static(&roster, "members", &[])?)?;
        let roles = members.iter().map(|member| {
            js.get_static(member, "role")
                .map(|role| js.equal(&role, &js.string("lead")))
        });
        if crate::team::Roster::lead_conflict(roles)? {
            let id = js.text(&js.get_static(team, "id")?).unwrap_or_default();
            return Err(js.error("Error", &crate::team::Roster::duplicate_lead(&id)));
        }
        Ok(())
    }
    fn migrate(&self, sessions: &J::Value, actions: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let iter = js.call_static(sessions, "values", &[])?;
        loop {
            let row = js.call_static(&iter, "next", &[])?;
            if js.truthy(&js.get_static(&row, "done")?) {
                break;
            }
            let pair = js.get_static(&row, "value")?;
            let link = js.get_static(&pair, "link")?;
            if !js.is_undefined(&link) {
                let release = js.call_static(actions, "linkAgent", &[link, js.boolean(true)])?;
                js.call_static(&pair, "release", &[])?;
                js.set_static(&pair, "release", &release)?;
                continue;
            }
            js.call_static(
                actions,
                "attach",
                &[js.get_static(&pair, "0")?, js.get_static(&pair, "1")?],
            )?;
        }
        Ok(())
    }
}
