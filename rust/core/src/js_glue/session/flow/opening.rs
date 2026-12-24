use super::{Flow, Js, JsResult};
use crate::js_glue::session::type_error;

pub(super) struct Open<V> {
    pub(super) direct: Option<V>,
    pub(super) admit: V,
    pub(super) resumed: V,
}
impl<J: Js> Flow<J> {
    pub(super) fn attach(&self, owner: &J::Value, admit: J::Value) -> JsResult<J> {
        let js = self.js;
        let definition = js.get_static(owner, "definition")?;
        let options = js.get_static(owner, "options")?;
        let team = js.record_static(&[
            ("owner", self.map("states", "has", std::slice::from_ref(owner))?),
            ("running", js.get_static(owner, "isRunning")?),
            ("supported", js.boolean(true)),
        ])?;
        let facts = js.record_static(&[
            ("open", self.opening(owner, (false, false, false), team)?),
            ("existing", js.boolean(false)),
            ("closed", self.map("closed", "has", std::slice::from_ref(owner))?),
            ("foreign", js.boolean(false)),
            ("sealed", js.undefined()),
            ("active", js.boolean(false)),
            ("observer", js.boolean(false)),
            ("runtime", js.boolean(false)),
            ("overlay", js.boolean(false)),
        ])?;
        let entry = self.invocation_entry(definition, &[options, js.object()?, self.runtime.clone(), facts])?;
        if !js.truthy(&entry) {
            return self.fail("team");
        }
        let state = self.begin(
            owner,
            js.get_static(&js.get_static(&entry, "grant")?, "open")?,
            Open {
                direct: None,
                admit,
                resumed: js.undefined(),
            },
        )?;
        js.set_static(&state, "team", &js.boolean(true))?;
        Ok(js.undefined())
    }
    pub(super) fn restore(&self, definition: J::Value, options: J::Value, create: J::Value) -> JsResult<J> {
        let js = self.js;
        let entry = if js.owns_slot(&self.host, "admitted")? {
            self.invocation_entry(
                definition.clone(),
                &[options.clone(), js.object()?, self.runtime.clone()],
            )?
        } else {
            self.h(
                "admitInvocation",
                &[definition.clone(), options.clone(), js.object()?, self.runtime.clone()],
            )?
        };
        if !js.truthy(&entry) {
            return Ok(js.undefined());
        }
        let snapshot = js.get_static(&options, "snapshot")?;
        let config = js.object()?;
        js.copy_except(&config, &options, &["snapshot"])?;
        self.h(
            "validateSessionSnapshot",
            &[
                snapshot.clone(),
                js.get_static(&definition, "id")?,
                js.get_static(&js.get_static(&definition, "skillOptions")?, "maxSkills")?,
            ],
        )?;
        js.set_static(&config, "conversationId", &js.get_static(&snapshot, "conversationId")?)?;
        let owner = js.invoke(&create, &js.undefined(), &[config])?;
        let skills = js.get_static(&snapshot, "skills")?;
        let pending =
            if !js.nullish(&skills) && js.truthy(&js.get_static(&js.get_static(&skills, "activated")?, "length")?) {
                self.h(
                    "captureResumedSkillActivations",
                    &[js.get_static(&snapshot, "skills")?, js.get_static(&owner, "skills")?],
                )?
            } else {
                js.undefined()
            };
        let direct = js.record_static(&[("engine", js.get_static(&self.runtime, "AgentSessionEngine")?)])?;
        let open = self.opening(&owner, (false, false, true), js.undefined())?;
        let receipt = self.h("sessionBinding", &[js.record_static(&[("open", open)])?])?;
        let state = self.begin(
            &owner,
            receipt,
            Open {
                direct: Some(direct),
                admit: js.undefined(),
                resumed: snapshot,
            },
        )?;
        if !js.is_undefined(&pending) {
            js.set_static(&state, "pendingSkills", &pending)?;
        }
        Ok(owner)
    }
    pub(super) fn expose(
        &self,
        owner: J::Value,
        team: J::Value,
        (name, instructions): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let state = self.state(&owner)?;
        let grant = self.map("teamGrants", "get", std::slice::from_ref(&state))?;
        if !js.truthy(&grant) || !js.truthy(&state) {
            return self.fail("managed");
        }
        let original = js.get_static(&owner, "options")?;
        js.set_static(&state, "managedConfiguration", &original)?;
        let object = js.global_value("Object")?;
        let descriptors = js.call_static(&object, "getOwnPropertyDescriptors", &[original])?;
        let desc = |v| js.record_static(&[("value", v), ("enumerable", js.boolean(true))]);
        js.set_static(
            &descriptors,
            "tools",
            &desc(js.call_static(&owner, "effectiveCatalog", &[])?)?,
        )?;
        let exposed = js.record_static(&[
            ("team", team),
            ("name", name),
            ("role", js.get_static(&grant, "role")?),
            ("tools", js.get_static(&grant, "tools")?),
            ("instructions", instructions),
        ])?;
        js.set_static(&descriptors, "team", &desc(js.freeze_object(exposed)?)?)?;
        let options = js.freeze_object(js.call_static(&object, "defineProperties", &[js.object()?, descriptors])?)?;
        js.call_static(
            &object,
            "defineProperty",
            &[
                owner.clone(),
                js.string("options"),
                js.record_static(&[("value", options)])?,
            ],
        )?;
        self.replace_profile(&owner, js.get_static(&state, "managedConfiguration")?)?;
        Ok(js.undefined())
    }
}

impl<J: Js> Flow<J> {
    pub(super) fn begin(&self, owner: &J::Value, opened: J::Value, open: Open<J::Value>) -> JsResult<J> {
        let Open { direct, admit, resumed } = open;
        let js = self.js;
        self.install_profile(owner, &opened)?;
        let team = js.get_static(&opened, "team")?;
        if js.truthy(&team) && !self.flag(&team, "admit")? {
            return self.fail("team");
        }

        let attachment = js.get_static(&opened, "attachment")?;
        let exposed = if self.is(&attachment, "memory", "defer")? {
            js.undefined()
        } else {
            js.get_static(owner, "memory")?
        };
        let history = js.get_static(owner, "currentHistory")?;
        let restore = |source, key, v| {
            if self.is(&attachment, source, "owner")? {
                js.call_static(v, "snapshot", &[])
            } else {
                js.opt_get(&resumed, key)
            }
        };
        let saved = restore("historySource", "history", &history)?;
        let memory = restore("memorySource", "memory", &exposed)?;
        let captured = self.capture(
            owner,
            js.record_static(&[
                (
                    "resumed",
                    if js.is_undefined(&resumed) {
                        js.undefined()
                    } else {
                        js.boolean(true)
                    },
                ),
                ("memory", memory),
                ("history", saved),
            ])?,
        )?;
        let config = js.get_static(&captured, "configuration")?;
        let transport = if let Some(binding) = direct {
            self.make_transport(binding, config)?
        } else {
            js.invoke(&admit, &js.undefined(), &[config])?
        };
        let state = self.install(owner, &opened, (transport, captured))?;
        self.attach_stores(owner, &state, (attachment, history, exposed))?;
        Ok(state)
    }
    fn install(&self, owner: &J::Value, opened: &J::Value, (transport, captured): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let profile = js.get_static(opened, "profile")?;
        let team = js.get_static(opened, "team")?;
        let spec = js.get(
            &profile,
            if js.is_undefined(&js.get_static(&transport, "instructions")?) {
                "system"
            } else {
                "supplied"
            },
        )?;
        let external = self.flag(&spec, "external")?;
        let system = if external {
            js.get_static(&spec, "placeholder")?
        } else {
            self.render(
                owner,
                &profile,
                (
                    js.get_static(&transport, "instructions")?,
                    &js.get_static(&spec, "source")?,
                ),
            )?
        };
        let state = js.record_static(&[
            ("engine", js.get_static(&transport, "engine")?),
            ("drive", js.get_static(&transport, "drive")?),
        ])?;
        if self.flag(&transport, "openObserved")? {
            js.set_static(&state, "openObserved", &js.get_static(&transport, "openObserved")?)?;
        }
        js.set_static(&state, "system", &system)?;
        js.set_static(&state, "tools", &js.get_static(&captured, "tools")?)?;
        js.set_static(&state, "toolSlots", &js.get_static(&transport, "toolSlots")?)?;
        js.set_static(&state, "lifecycle", &js.get_static(&captured, "lifecycle")?)?;
        js.set_static(&state, "hasSkills", &js.get_static(&profile, "skills")?)?;
        if external {
            js.set_static(&state, "externalTeamInstructions", &js.boolean(true))?;
        }
        if js.truthy(&team) {
            self.map("teamGrants", "set", &[state.clone(), team])?;
        }
        if self.flag(&spec, "forced")? {
            js.set_static(&state, "forcedSystem", &self.forced(system)?)?;
        }
        self.map("states", "set", &[owner.clone(), state.clone()])?;
        Ok(state)
    }
    fn attach_stores(
        &self,
        owner: &J::Value,
        state: &J::Value,
        (attachment, history, exposed): (J::Value, J::Value, J::Value),
    ) -> JsResult<J, ()> {
        let js = self.js;
        match js.text(&js.get_static(&attachment, "history")?).as_deref() {
            Some("shared") => js.set_static(state, "history", &history)?,
            Some("mirror") => js.set_static(state, "history", &self.history(owner, state, &history)?)?,
            _ => {}
        }
        match js.text(&js.get_static(&attachment, "memory")?).as_deref() {
            Some("share") => {
                js.set_static(state, "memory", &exposed)?;
                js.set_static(state, "sharedMemory", &js.boolean(true))?;
            }
            Some("mirror") => js.set_static(state, "memory", &self.memory(owner, state, &exposed)?)?,
            _ => {}
        }
        Ok(())
    }
    pub(super) fn forced(&self, system: J::Value) -> JsResult<J> {
        let js = self.js;
        self.h(
            "agentPolicy",
            &[
                js.string("turnContentSystem"),
                js.record_static(&[("system", system), ("forced", js.boolean(true))])?,
            ],
        )
    }
    fn make_transport(&self, binding: J::Value, config: J::Value) -> JsResult<J> {
        let js = self.js;
        let engine = js
            .construct(&js.get_static(&binding, "engine")?, &[js.stringify(config)?])
            .map_err(|error| type_error(js, error))?;
        for (slot, method) in [("history", "attachHistory"), ("memory", "attachMemory")] {
            let value = js.get(&binding, slot)?;
            if js.truthy(&value) {
                js.call(&engine, method, &[value])?;
            }
        }
        self.h("transport", &[engine])
    }
}
