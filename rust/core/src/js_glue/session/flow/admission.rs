use super::opening::Open;
use super::{Flow, Js, JsResult, Operation};

struct Admission<'a, V> {
    owner: &'a V,
    state: V,
    options: V,
    inputs: V,
}
impl<J: Js> Flow<J> {
    pub(super) fn foreign(&self, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        let history = js.get_static(owner, "currentHistory")?;
        Ok(js.boolean(!js.is_instance(&history, &js.get_static(&self.host, "History")?)?))
    }
    pub(super) fn session_error(&self, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        let denial = js.record_static(&[("closed", self.map("closed", "has", std::slice::from_ref(owner))?)])?;
        self.h(
            "hostError",
            &[self.h("sessionBinding", &[js.record_static(&[("denial", denial)])?])?],
        )
    }
    pub(super) fn opening(
        &self,
        owner: &J::Value,
        (history, memory, restored): (bool, bool, bool),
        team: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let options = js.get_static(owner, "options")?;
        let present = |key| -> JsResult<J> { Ok(js.boolean(!js.is_undefined(&js.get(&options, key)?))) };
        let facts = js.record_static(&[
            ("history", present("history")?),
            ("memory", present("memory")?),
            (
                "historyExposed",
                self.map("historyExposed", "has", std::slice::from_ref(owner))?,
            ),
            (
                "memoryExposed",
                self.map("memoryExposed", "has", std::slice::from_ref(owner))?,
            ),
            ("sharedHistory", js.boolean(history)),
            ("memoryIdentity", js.boolean(memory)),
            (
                "memoryInstance",
                js.boolean(js.is_instance(
                    &js.get_static(&options, "memory")?,
                    &js.get_static(&self.host, "AgentMemory")?,
                )?),
            ),
            ("retention", present("imageRetention")?),
            ("restored", js.boolean(restored)),
        ])?;
        js.record_static(&[
            ("profile", self.capture_profile(owner)?),
            ("attachment", facts),
            ("team", team),
        ])
    }
    pub(super) fn enter(
        &self,
        owner: &J::Value,
        invocation: J::Value,
        operation: super::Operation<'_, J::Value>,
    ) -> JsResult<J> {
        let js = self.js;
        let state = self.state(owner)?;
        let mut options = js.opt_get_static(&state, "managedConfiguration")?;
        if js.nullish(&options) {
            options = js.get_static(owner, "options")?;
        }
        let mut extras = None;
        if let Some(grant) = self.repeatable([owner, &state, &options], &operation)? {
            let found = self.extras(&options, &invocation)?;
            if found.is_empty(js)? {
                let invocation = js.freeze_object(js.object()?)?;
                return js.record_static(&[("grant", grant), ("invocation", invocation), ("state", state)]);
            }
            extras = Some(found);
        }
        let inputs = self.session_inputs(&options)?;
        let data = Admission {
            owner,
            state,
            options,
            inputs,
        };
        let op = operation.op;
        let options = &data.options;
        let (definition, lease) = self.lease_facts(&data, &operation)?;
        let extras = match extras {
            Some(found) => found,
            None => self.extras(options, &invocation)?,
        };
        let entry = self.admit_invocation(definition, [options, &invocation, &lease], extras)?;
        self.admitted(data, op, entry)
    }
    /// The last grant of an idle session, unless this operation adds something to it.
    fn repeatable(
        &self,
        [owner, state, options]: [&J::Value; 3],
        operation: &Operation<'_, J::Value>,
    ) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let plain = js.is_undefined(operation.config) && js.is_undefined(operation.instructions);
        if !plain || !js.truthy(state) {
            return Ok(None);
        }
        let Some(grant) = self.permit(state, options, operation.op)? else {
            return Ok(None);
        };
        let facts = self.h("standing", &[owner.clone(), state.clone()])?;
        let busy = js.numeric(&facts) != Some(0.0) || js.truthy(&self.foreign(owner)?);
        Ok((!busy).then_some(grant))
    }
    fn lease_facts(
        &self,
        data: &Admission<'_, J::Value>,
        operation: &super::Operation<'_, J::Value>,
    ) -> JsResult<J, (J::Value, J::Value)> {
        let js = self.js;
        let owner = data.owner;
        let state = &data.state;
        let options = &data.options;
        let exists = js.truthy(state);
        let shared = js.equal(
            &js.get_static(owner, "currentHistory")?,
            &js.get_static(options, "history")?,
        );
        let instance = js.is_instance(
            &js.get_static(options, "memory")?,
            &js.get_static(&self.host, "AgentMemory")?,
        )?;
        let identity =
            !exists && instance && js.equal(&js.get_static(options, "memory")?, &js.get_static(owner, "memory")?);
        let definition = js.get_static(owner, "definition")?;
        if exists {
            let lease = self.existing_lease(data, operation, (shared, instance, identity))?;
            return Ok((definition, lease));
        }
        let lease = self.new_lease(data, operation, (shared, instance, identity))?;
        Ok((definition, lease))
    }
    fn existing_lease(
        &self,
        data: &Admission<'_, J::Value>,
        operation: &super::Operation<'_, J::Value>,
        (shared, instance, identity): (bool, bool, bool),
    ) -> JsResult<J> {
        let js = self.js;
        let owner = data.owner;
        let state = &data.state;
        let config = operation.config;
        let op = operation.op;
        let present = |v, key| -> JsResult<J> { Ok(js.boolean(!js.is_undefined(&js.opt_get(v, key)?))) };
        let yes = |v, key| -> JsResult<J> { Ok(js.boolean(js.equal(&js.opt_get(v, key)?, &js.boolean(true)))) };
        js.record_static(&[
            ("closed", self.map("closed", "has", std::slice::from_ref(owner))?),
            ("foreign", self.foreign(owner)?),
            ("existing", js.boolean(true)),
            ("sealed", js.get_static(state, "sealed")?),
            ("running", js.get_static(owner, "isRunning")?),
            ("trace", present(&data.inputs, "traceId")?),
            ("open", js.undefined()),
            ("memoryInstance", js.boolean(instance)),
            ("memoryIdentity", js.boolean(identity)),
            ("history", js.boolean(shared)),
            ("runtime", js.boolean(!js.is_undefined(config))),
            ("stream", js.boolean(op == "stream")),
            ("compact", js.boolean(op == "compact")),
            ("inject", js.boolean(op == "inject")),
            ("team", js.get_static(state, "team")?),
            ("active", present(state, "active")?),
            (
                "observer",
                self.map("observerRuns", "has", std::slice::from_ref(owner))?,
            ),
            ("external", yes(state, "externalTeamInstructions")?),
            ("overlay", js.boolean(!js.is_undefined(operation.instructions))),
            ("storage", present(config, "ownedMemoryStore")?),
            ("bound", yes(state, "bound")?),
            ("tracker", present(config, "lifecycleTracker")?),
            ("tracking", present(state, "tracking")?),
            ("oneShot", yes(config, "oneShot")?),
            ("pending", present(state, "pendingSkills")?),
            ("skills", js.get_static(state, "hasSkills")?),
            (
                "lifecycle",
                self.lifecycle_kind(&data.options, js.truthy(&js.get_static(state, "lifecycle")?))?,
            ),
        ])
    }
    fn new_lease(
        &self,
        data: &Admission<'_, J::Value>,
        operation: &super::Operation<'_, J::Value>,
        (shared, instance, identity): (bool, bool, bool),
    ) -> JsResult<J> {
        let js = self.js;
        let owner = data.owner;
        let inputs = &data.inputs;
        let op = operation.op;
        let config = operation.config;
        let present = |v, key| -> JsResult<J> { Ok(js.boolean(!js.is_undefined(&js.opt_get(v, key)?))) };
        let lease = js.record_static(&[
            ("closed", self.map("closed", "has", std::slice::from_ref(owner))?),
            ("foreign", self.foreign(owner)?),
            ("existing", js.boolean(false)),
            ("sealed", js.undefined()),
            ("running", js.get_static(owner, "isRunning")?),
            ("trace", present(inputs, "traceId")?),
            ("open", self.opening(owner, (shared, identity, false), js.undefined())?),
            ("memoryInstance", js.boolean(instance)),
            ("memoryIdentity", js.boolean(identity)),
            ("history", js.boolean(shared)),
            ("team", js.undefined()),
            ("runtime", js.boolean(!js.is_undefined(config))),
            ("stream", js.boolean(op == "stream")),
            ("compact", js.boolean(op == "compact")),
            ("inject", js.boolean(op == "inject")),
            ("active", js.boolean(false)),
            (
                "observer",
                self.map("observerRuns", "has", std::slice::from_ref(owner))?,
            ),
            ("external", present(inputs, "team")?),
        ])?;
        js.spread(&lease, self.lifecycle_facts(data, operation)?)?;
        Ok(lease)
    }
    fn lifecycle_kind(&self, options: &J::Value, active: bool) -> JsResult<J> {
        let js = self.js;
        Ok(js.string(if !active {
            "inactive"
        } else if js.nullish(&js.get_static(options, "onEvent")?) {
            "hooks"
        } else {
            "observedHooks"
        }))
    }
    fn lifecycle_facts(
        &self,
        data: &Admission<'_, J::Value>,
        operation: &super::Operation<'_, J::Value>,
    ) -> JsResult<J> {
        let js = self.js;
        let inputs = &data.inputs;
        let config = operation.config;
        let instructions = operation.instructions;
        let present = |v, key| -> JsResult<J> { Ok(js.boolean(!js.is_undefined(&js.opt_get(v, key)?))) };
        let yes = |v, key| -> JsResult<J> { Ok(js.boolean(js.equal(&js.opt_get(v, key)?, &js.boolean(true)))) };
        js.record_static(&[
            ("overlay", js.boolean(!js.is_undefined(instructions))),
            ("storage", present(config, "ownedMemoryStore")?),
            ("bound", js.boolean(false)),
            ("tracker", present(config, "lifecycleTracker")?),
            ("tracking", js.boolean(false)),
            ("oneShot", yes(config, "oneShot")?),
            ("pending", js.boolean(false)),
            ("skills", js.undefined()),
            (
                "lifecycle",
                self.lifecycle_kind(&data.options, js.truthy(&present(inputs, "lifecycleHooks")?))?,
            ),
        ])
    }
    fn admitted(&self, data: Admission<'_, J::Value>, op: &str, entry: J::Value) -> JsResult<J> {
        let js = self.js;
        let Admission {
            owner, options, state, ..
        } = data;
        if !js.truthy(&entry) {
            return Ok(js.undefined());
        }
        let grant = js.get_static(&entry, "grant")?;
        if self.flag(&grant, "busy")? {
            let busy = js.get_static(&grant, "busy")?;
            let diag = match js.text(&busy).as_deref() {
                Some("compact") => self.diagnostic("compact")?,
                Some(_) => self.field(owner, "busy")?,
                None => busy,
            };
            return js.record_static(&[("denial", self.h("hostError", &[diag])?)]);
        }
        let memory = if self.flag(&grant, "memory")? {
            let handle = self.shared_memory(&js.get_static(&options, "memory")?)?;
            if !js.truthy(&handle) {
                return Ok(js.undefined());
            }
            handle
        } else {
            js.undefined()
        };
        let history = if self.flag(&grant, "history")? {
            let handle = self.h(
                "sharedRunHistory",
                &[
                    js.get_static(owner, "currentHistory")?,
                    js.get_static(&self.runtime, "RunHistoryHandle")?,
                ],
            )?;
            if !js.truthy(&handle) {
                return Ok(js.undefined());
            }
            handle
        } else {
            js.undefined()
        };
        let state = if js.truthy(&state) {
            state
        } else {
            self.direct(owner, &grant, (history, memory))?
        };
        self.retain_entry(state.clone(), &[options, js.string(op), grant])?;
        js.set_static(&entry, "state", &state)?;
        Ok(entry)
    }
    fn direct(&self, owner: &J::Value, grant: &J::Value, (history, memory): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let direct = js.record_static(&[
            ("engine", js.get_static(&self.runtime, "AgentSessionEngine")?),
            ("history", history),
            ("memory", memory),
        ])?;
        self.begin(
            owner,
            js.get_static(grant, "open")?,
            Open {
                direct: Some(direct),
                admit: js.undefined(),
                resumed: js.undefined(),
            },
        )
    }
}
