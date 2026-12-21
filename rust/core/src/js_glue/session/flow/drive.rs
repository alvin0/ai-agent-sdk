use super::{Flow, Js, JsResult, Transition};

// Private handles for one synchronous preparation. Nothing here survives
// the call. Only callback-visible data belongs on the retained JS object.
pub(super) struct Setup<V> {
    pub(super) owner: V,
    pub(super) state: V,
    pub(super) definition: V,
    pub(super) options: V,
    pub(super) inputs: V,
    pub(super) profile: V,
    pub(super) run: V,
    pub(super) invocation: V,
    pub(super) grant: V,
    context: V,
    config: V,
}

pub(super) struct Model<V> {
    pub(super) request: V,
    pub(super) format: V,
    pub(super) forced: V,
}
pub(super) struct Extras<V> {
    pub(super) binding: V,
    pub(super) observation: V,
    pub(super) programs: V,
    prepare: V,
}

pub(super) struct Prepared<V> {
    pub(super) setup: Setup<V>,
    pub(super) model: Model<V>,
    pub(super) ids: V,
    pub(super) extras: Extras<V>,
}

impl<J: Js> Flow<J> {
    fn identity(&self, run: &J::Value, trace: J::Value, stream: &J::Value) -> JsResult<J> {
        let js = self.js;
        match js.text(&js.get(run, "identity")?).as_deref() {
            Some("delivery") => Ok(stream.clone()),
            Some("session") => js.record(&[
                ("traceId", trace),
                ("reportTraceId", self.h("runTraceId", &[])?),
                ("parentSpanId", self.h("runSpanId", &[])?),
                ("firstModel", js.undefined()),
            ]),
            _ => {
                let ids = self.h("turnIdentity", &[])?;
                js.record(&[
                    ("traceId", js.get(&ids, "runId")?),
                    ("reportTraceId", js.get(&ids, "traceId")?),
                    ("parentSpanId", js.get(&ids, "spanId")?),
                    ("firstModel", js.get(&ids, "firstModel")?),
                ])
            }
        }
    }
    pub(super) fn prepare(&self, d: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let owner = js.get(d, "owner")?;
        let state = js.get(d, "state")?;
        self.h("driveInputs", std::slice::from_ref(d))?;
        let definition = js.get(d, "definition")?;
        let options = js.get(d, "options")?;
        let inputs = js.get(d, "inputs")?;
        let supplied = js.get(&inputs, "traceId")?;
        let tools = js.get(d, "tools")?;
        let profile = js.get(d, "profile")?;
        let selected = self.select(js.get(&state, "toolSlots")?, &tools)?;
        let surface = self.surface(&owner, &selected, js.undefined())?;
        let managed = js.get(&state, "managedConfiguration")?;
        let source = js.get(if js.nullish(&managed) { &options } else { &managed }, "tools")?;
        let config = js.get(d, "configuration")?;
        let memory = self.h("ownedMemoryStore", std::slice::from_ref(&config))?;
        let context = js.get(&profile, "bindings")?;
        let grant = js.get(d, "grant")?;
        let run = js.get(&grant, "run")?;
        let invocation = js.get(d, "invocation")?;
        js.set(d, "context", &context)?;
        js.set(d, "run", &run)?;
        js.call(&js.global_value("Object")?, "assign", &[d.clone(), surface])?;
        let setup = Setup {
            owner,
            state,
            definition,
            options,
            inputs,
            profile,
            run,
            invocation,
            grant,
            context,
            config,
        };
        let model = self.request(d, &setup)?;
        let stream = js.get(d, "stream")?;
        let ids = self.identity(&setup.run, supplied, &stream)?;
        let invocation_context = self.h("invocationContext", &[setup.definition.clone(), setup.owner.clone()])?;
        js.set(d, "ids", &ids)?;
        let extras = self.program(d, &setup, (source, &memory))?;
        let frame = Prepared {
            setup,
            model,
            ids,
            extras,
        };
        let slots = self.slots(d, &frame, memory)?;
        let effects = self.h("bindEffects", &[d.clone(), invocation_context, slots.clone()])?;
        js.set(d, "effects", &effects)?;
        js.set(d, "command", &self.command(d, &frame, (&slots, &effects))?)
    }
    fn request(&self, d: &J::Value, setup: &Setup<J::Value>) -> JsResult<J, Model<J::Value>> {
        let js = self.js;
        let owner = &setup.owner;
        let state = &setup.state;
        let invocation = &setup.invocation;
        let definition = &setup.definition;
        let team = js.get(d, "team")?;
        let instructions = js.get(d, "instructions")?;
        let profile = &setup.profile;
        let run = &setup.run;
        let context = &setup.context;
        let signal = js.get(&js.get(d, "scope")?, "signal")?;
        let overlay = if self.is(context, "instructions", "team")? {
            js.opt_get(&team, "instructions")?
        } else {
            instructions
        };
        let refresh = self.flag(run, "refresh")?;
        let system = if refresh {
            self.system(owner, overlay.clone(), true)?
        } else {
            js.get(state, "system")?
        };
        let forced = if refresh && self.is(profile, "refresh", "forced")? {
            self.forced(system.clone())?
        } else {
            js.get(state, "forcedSystem")?
        };
        let format = js.get(
            if self.is(run, "format", "invocation")? {
                invocation
            } else {
                definition
            },
            "outputFormat",
        )?;
        let request = self.h(
            "sessionRequest",
            &[
                definition.clone(),
                invocation.clone(),
                js.call(owner, "callConfig", std::slice::from_ref(invocation))?,
                system,
                js.get(d, "modelTools")?,
                format.clone(),
                signal,
            ],
        )?;
        js.set(d, "overlay", &overlay)?;
        js.set(d, "forced", &forced)?;
        js.set(d, "request", &request)?;
        Ok(Model {
            request,
            format,
            forced,
        })
    }
    fn program(
        &self,
        d: &J::Value,
        setup: &Setup<J::Value>,
        (source, memory): (J::Value, &J::Value),
    ) -> JsResult<J, Extras<J::Value>> {
        let js = self.js;
        let owner = &setup.owner;
        let definition = &setup.definition;
        let options = &setup.options;
        let profile = &setup.profile;
        let run = &setup.run;
        let context = &setup.context;
        let config = setup.config.clone();
        let compaction = self.compaction(owner)?;
        let observation = if self.flag(profile, "observed")? {
            js.get(options, "observation")?
        } else {
            js.undefined()
        };
        let prepare = js.opt_get(&config, "prepareTools")?;
        let programs = self.h(
            "programConfig",
            &[
                js.get(options, "experimentalPrograms")?,
                js.get(definition, "nativeTools")?,
                js.get(definition, "toolChoice")?,
            ],
        )?;
        let question = self.question(setup, &programs)?;
        let program_source = if self.is(context, "programSource", "static")? {
            js.undefined()
        } else {
            source
        };
        let binding = if self.is(run, "memory", "bind")? {
            js.record(&[
                ("config", js.get(memory, "descriptor")?),
                ("agentId", js.get(definition, "id")?),
                ("conversationId", js.get(owner, "conversationId")?),
            ])?
        } else {
            js.undefined()
        };
        if !js.is_undefined(&programs) {
            js.set(d, "programSource", &program_source)?;
            js.set(d, "question", &question)?;
            js.set(d, "runtimeTools", &js.array(&[])?)?;
        }
        if !js.is_undefined(&prepare) {
            js.set(d, "prepare", &prepare)?;
        }
        js.set(d, "memoryBinding", &binding)?;
        js.set(d, "compaction", &compaction)?;
        js.set(d, "observation", &observation)?;
        Ok(Extras {
            binding,
            observation,
            programs,
            prepare,
        })
    }
    fn question(&self, setup: &Setup<J::Value>, programs: &J::Value) -> JsResult<J> {
        let js = self.js;
        let owner = &setup.owner;
        let profile = &setup.profile;
        let inputs = &setup.inputs;
        let question = if js.is_undefined(programs) {
            js.undefined()
        } else {
            self.h(
                "programQuestion",
                &[
                    js.get(profile, "interactive")?,
                    self.broker(owner)?,
                    js.get(inputs, "userInputTimeoutMs")?,
                ],
            )?
        };
        Ok(question)
    }
    fn capability(&self, d: &J::Value, enabled: bool, callback: Transition<J>) -> JsResult<J> {
        if enabled {
            self.bind(d, callback)
        } else {
            Ok(self.js.undefined())
        }
    }
    fn slots(&self, d: &J::Value, frame: &Prepared<J::Value>, memory: J::Value) -> JsResult<J> {
        let setup = &frame.setup;
        let js = self.js;
        let owner = &setup.owner;
        let state = &setup.state;
        let profile = &setup.profile;
        let run = &setup.run;
        let programs = !js.is_undefined(&frame.extras.programs);
        let slots = js.record(&[
            ("trailingSchemas", js.get(&setup.context, "trailingSchemas")?),
            (
                "managedControl",
                self.capability(d, self.flag(run, "managed")?, Self::control)?,
            ),
            (
                "takeDetachedAround",
                self.capability(d, self.flag(profile, "around")?, Self::around)?,
            ),
            ("lifecycle", js.get(state, "lifecycle")?),
            (
                "programHost",
                if programs {
                    js.record(&[
                        ("question", js.get(d, "question")?),
                        ("binding", js.get(state, "engine")?),
                        ("generation", self.h("programGenerations", &[])?),
                        ("source", self.bind(d, Self::source)?),
                    ])?
                } else {
                    js.undefined()
                },
            ),
            ("captureRequestCatalog", self.capability(d, programs, Self::catalog)?),
            ("memoryStore", js.opt_get(&memory, "store")?),
            (
                "discoverSkills",
                self.capability(d, self.flag(run, "discovery")?, Self::skills_start)?,
            ),
            (
                "prepareToolSources",
                self.capability(d, !js.is_undefined(&frame.extras.prepare), Self::tool_sources)?,
            ),
        ])?;
        self.h("slotIdentity", &[d.clone(), slots.clone()])?;
        let broker = self.broker(owner)?;
        let maintain = self.capability(d, !self.is(profile, "compaction", "disabled")?, Self::maintain)?;
        self.h("slotContext", &[d.clone(), slots.clone(), broker, maintain])?;
        Ok(slots)
    }
}
