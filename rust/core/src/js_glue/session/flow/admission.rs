use super::opening::Open;
use super::{Flow, Js, JsResult};

struct Admission<'a, V> {
    owner: &'a V,
    state: V,
    options: V,
    inputs: V,
}
impl<J: Js> Flow<J> {
    pub(super) fn foreign(&self, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        let entries = js.get(&js.get(owner, "currentHistory")?, "entries")?;
        Ok(js.boolean(!js.equal(&entries, &js.get(&self.host, "canonicalHistoryEntries")?)))
    }
    pub(super) fn session_error(&self, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        let denial = js.record(&[("closed", self.map("closed", "has", std::slice::from_ref(owner))?)])?;
        self.h(
            "hostError",
            &[self.h("sessionBinding", &[js.record(&[("denial", denial)])?])?],
        )
    }
    pub(super) fn opening(
        &self,
        owner: &J::Value,
        (history, memory, restored): (bool, bool, bool),
        team: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let options = js.get(owner, "options")?;
        let present = |key| -> JsResult<J> { Ok(js.boolean(!js.is_undefined(&js.get(&options, key)?))) };
        let facts = js.record(&[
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
                js.boolean(js.is_instance(&js.get(&options, "memory")?, &js.get(&self.host, "AgentMemory")?)?),
            ),
            ("retention", present("imageRetention")?),
            ("restored", js.boolean(restored)),
        ])?;
        self.h("opening", &[owner.clone(), facts, team])
    }
    pub(super) fn enter(
        &self,
        owner: &J::Value,
        invocation: J::Value,
        operation: super::Operation<'_, J::Value>,
    ) -> JsResult<J> {
        let js = self.js;
        let state = self.state(owner)?;
        let mut options = js.opt_get(&state, "managedConfiguration")?;
        if js.nullish(&options) {
            options = js.get(owner, "options")?;
        }
        let inputs = self.h("sessionInputs", std::slice::from_ref(&options))?;
        let data = Admission {
            owner,
            state,
            options,
            inputs,
        };
        let op = operation.op;
        let state = &data.state;
        let options = &data.options;
        let (definition, lease) = self.lease_facts(&data, &operation)?;
        let entry = self.h(
            "admitInvocation",
            &[
                definition,
                options.clone(),
                invocation,
                self.runtime.clone(),
                lease,
                state.clone(),
                js.string(op),
            ],
        )?;
        self.admitted(data, op, entry)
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
        let inputs = &data.inputs;
        let exists = js.truthy(state);
        let op = operation.op;
        let config = operation.config;
        let shared = js.equal(&js.get(owner, "currentHistory")?, &js.get(options, "history")?);
        let instance = js.is_instance(&js.get(options, "memory")?, &js.get(&self.host, "AgentMemory")?)?;
        let identity = !exists && instance && js.equal(&js.get(options, "memory")?, &js.get(owner, "memory")?);
        let definition = js.get(owner, "definition")?;
        if exists {
            let flags = js.record(&[
                ("open", js.undefined()),
                ("memoryInstance", js.boolean(instance)),
                ("memoryIdentity", js.boolean(identity)),
                ("history", js.boolean(shared)),
                ("runtime", js.boolean(!js.is_undefined(config))),
                ("stream", js.boolean(op == "stream")),
                ("compact", js.boolean(op == "compact")),
                ("inject", js.boolean(op == "inject")),
            ])?;
            let lease = self.h(
                "existingLease",
                &[
                    owner.clone(),
                    state.clone(),
                    inputs.clone(),
                    config.clone(),
                    flags,
                    js.boolean(!js.is_undefined(operation.instructions)),
                ],
            )?;
            return Ok((definition, lease));
        }
        let lease = self.new_lease(data, operation, (shared, instance, identity))?;
        Ok((definition, lease))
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
        let lease = js.record(&[
            ("closed", self.map("closed", "has", std::slice::from_ref(owner))?),
            ("foreign", self.foreign(owner)?),
            ("existing", js.boolean(false)),
            ("sealed", js.undefined()),
            ("running", js.get(owner, "isRunning")?),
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
        js.record(&[
            ("overlay", js.boolean(!js.is_undefined(instructions))),
            ("storage", present(config, "ownedMemoryStore")?),
            ("bound", js.boolean(false)),
            ("tracker", present(config, "lifecycleTracker")?),
            ("tracking", js.boolean(false)),
            ("oneShot", yes(config, "oneShot")?),
            ("pending", js.boolean(false)),
            ("skills", js.undefined()),
            ("lifecycle", present(inputs, "lifecycleHooks")?),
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
        let grant = js.get(&entry, "grant")?;
        if self.flag(&grant, "busy")? {
            let diag = if self.is(&grant, "busy", "compact")? {
                self.diagnostic("compact")?
            } else {
                self.field(owner, "busy")?
            };
            return js.record(&[("denial", self.h("hostError", &[diag])?)]);
        }
        let memory = if self.flag(&grant, "memory")? {
            let handle = self.h(
                "sharedRunMemory",
                &[js.get(&options, "memory")?, js.get(&self.runtime, "RunMemoryHandle")?],
            )?;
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
                    js.get(owner, "currentHistory")?,
                    js.get(&self.runtime, "RunHistoryHandle")?,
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
        self.h("retainAdmission", &[state.clone(), options, js.string(op), grant])?;
        js.set(&entry, "state", &state)?;
        Ok(entry)
    }
    fn direct(&self, owner: &J::Value, grant: &J::Value, (history, memory): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let direct = js.record(&[
            ("engine", js.get(&self.runtime, "AgentSessionEngine")?),
            ("history", history),
            ("memory", memory),
        ])?;
        self.begin(
            owner,
            js.get(grant, "open")?,
            Open {
                direct: Some(direct),
                admit: js.undefined(),
                resumed: js.undefined(),
            },
        )
    }
}
