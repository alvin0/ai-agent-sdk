//! Prepare a run in one synchronous step. Rust holds each value until the
//! step ends. The retained JS frame gets only what a later callback reads.
use super::{Flow, Js, JsResult, Transition};
use crate::js_glue::{request_facts, tool_flow::question};

// Nothing here survives the call.
pub(super) struct Setup<V> {
    pub(super) owner: V,
    pub(super) state: V,
    pub(super) definition: V,
    pub(super) options: V,
    pub(super) inputs: V,
    pub(super) team: V,
    pub(super) caller: Option<V>,
    pub(super) tools: V,
    pub(super) profile: V,
    pub(super) run: V,
    pub(super) invocation: V,
    pub(super) grant: V,
    pub(super) context: V,
    pub(super) config: V,
    pub(super) instructions: V,
    pub(super) input: V,
    pub(super) run_id: V,
    pub(super) stream: V,
    pub(super) schemas: V,
    pub(super) model_tools: V,
    pub(super) signal: V,
    pub(super) source_failed: bool,
    count: V,
    trace: V,
    source: V,
}

pub(super) struct Model<V> {
    pub(super) request: V,
    pub(super) format: V,
    pub(super) forced: V,
    overlay: V,
}
pub(super) struct Extras<V> {
    pub(super) binding: V,
    pub(super) observation: V,
    pub(super) programs: V,
    prepare: V,
    compaction: V,
    question: V,
    source: V,
}
pub(super) struct Identity<V> {
    pub(super) trace: V,
    pub(super) report: V,
    pub(super) parent: V,
    pub(super) first: V,
}

pub(super) struct Prepared<V> {
    pub(super) setup: Setup<V>,
    pub(super) model: Model<V>,
    pub(super) extras: Extras<V>,
    pub(super) ids: Identity<V>,
}

// The arguments of one engine drive.
pub(super) struct Ready<V> {
    pub(super) command: V,
    pub(super) effects: V,
    pub(super) publish: V,
}

impl<J: Js> Flow<J> {
    fn identity(&self, setup: &Setup<J::Value>) -> JsResult<J, Identity<J::Value>> {
        let js = self.js;
        let source = match js.text(&js.get_static(&setup.run, "identity")?).as_deref() {
            Some("session") => {
                return Ok(Identity {
                    trace: setup.trace.clone(),
                    report: self.h("runTraceId", &[])?,
                    parent: self.h("runSpanId", &[])?,
                    first: js.undefined(),
                });
            }
            Some("delivery") => setup.stream.clone(),
            _ => self.h("driveIdentity", &[])?,
        };
        let [trace, report, parent, first] =
            js.read_slots(&source, ["traceId", "reportTraceId", "parentSpanId", "firstModel"])?;
        Ok(Identity {
            trace,
            report,
            parent,
            first,
        })
    }
    fn setup(&self, d: &J::Value) -> JsResult<J, Setup<J::Value>> {
        let js = self.js;
        let [owner, state, config, grant, invocation] =
            js.read_slots(d, ["owner", "state", "configuration", "grant", "invocation"])?;
        let [scope, instructions, input, run_id, stream] =
            js.read_slots(d, ["scope", "instructions", "input", "runId", "stream"])?;
        let [definition, options] = js.read_slots(&owner, ["definition", "options"])?;
        let inputs = self.session_inputs(&options)?;
        let team = js.get_static(&inputs, "team")?;
        let tools = js.get_static(&state, "tools")?;
        let profile = self.profile(&owner)?;
        let trace = js.get_static(&inputs, "traceId")?;
        let selected = self.select(js.get_static(&state, "toolSlots")?, &tools)?;
        let [schemas, count, model_tools] = self.surface(&owner, &profile, (&selected, js.undefined()))?;
        let managed = js.get_static(&state, "managedConfiguration")?;
        let (caller, source) = if js.nullish(&managed) {
            (None, &options)
        } else {
            let caller = js.opt_get_static(&js.opt_get_static(&team, "team")?, "caller")?;
            ((!js.is_undefined(&caller)).then_some(caller), &managed)
        };
        let source = js.get_static(source, "tools")?;
        let context = js.get_static(&profile, "bindings")?;
        let run = js.get_static(&grant, "run")?;
        Ok(Setup {
            owner,
            state,
            definition,
            options,
            inputs,
            team,
            caller,
            tools,
            profile,
            run,
            invocation,
            grant,
            context,
            config,
            instructions,
            input,
            run_id,
            stream,
            schemas,
            model_tools,
            signal: js.get_static(&scope, "signal")?,
            count,
            source_failed: false,
            trace,
            source,
        })
    }
    pub(super) fn prepare(&self, d: &J::Value) -> JsResult<J, Ready<J::Value>> {
        let setup = self.setup(d)?;
        let memory = self.h("ownedMemoryStore", std::slice::from_ref(&setup.config))?;
        let model = self.request(&setup)?;
        let ids = self.identity(&setup)?;
        let context = self.h("invocationContext", &[setup.definition.clone(), setup.owner.clone()])?;
        let extras = self.program(&setup, &memory)?;
        let mut frame = Prepared {
            setup,
            model,
            extras,
            ids,
        };
        self.retain(d, &frame)?;
        let (slots, sources) = self.slots(d, &frame, &memory)?;
        if !self.js.is_undefined(&frame.extras.prepare)
            && let Err(error) = self.capture_sources(d, &frame.setup, &slots)
        {
            self.js.set_static(d, "sourceFailure", &self.js.caught(error)?)?;
            frame.setup.source_failed = true;
        }
        let effects = self.effects(&frame, &slots, context)?;
        self.js.set_static(d, "effects", &effects)?;
        Ok(Ready {
            command: self.command(&frame, (&effects, self.js.get_static(d, "callbackFacts")?), sources)?,
            publish: self.publisher(d, &frame)?,
            effects,
        })
    }
    fn retain(&self, d: &J::Value, frame: &Prepared<J::Value>) -> JsResult<J, ()> {
        let js = self.js;
        let Prepared {
            setup, model, extras, ..
        } = frame;
        let mut fields = vec![
            ("definition", setup.definition.clone()),
            ("inputs", setup.inputs.clone()),
            ("tools", setup.tools.clone()),
            ("profile", setup.profile.clone()),
            ("context", setup.context.clone()),
            ("schemas", setup.schemas.clone()),
            ("staticSchemaCount", setup.count.clone()),
            ("modelTools", setup.model_tools.clone()),
            ("overlay", model.overlay.clone()),
            ("forced", model.forced.clone()),
            ("request", model.request.clone()),
            ("compaction", extras.compaction.clone()),
        ];
        if let Some(caller) = &setup.caller {
            fields.push(("caller", caller.clone()));
        }
        if !js.is_undefined(&extras.programs) {
            fields.extend([
                ("programSource", extras.source.clone()),
                ("question", extras.question.clone()),
                ("runtimeTools", js.array(&[])?),
            ]);
        }
        if !js.is_undefined(&extras.prepare) {
            fields.push(("prepare", extras.prepare.clone()));
        }
        js.extend(d, &fields)
    }
    fn request(&self, setup: &Setup<J::Value>) -> JsResult<J, Model<J::Value>> {
        let js = self.js;
        let Setup {
            owner,
            state,
            profile,
            run,
            invocation,
            definition,
            signal,
            ..
        } = setup;
        let prompt = setup
            .caller
            .as_ref()
            .map(|caller| js.get_static(caller, "prompt"))
            .transpose()?;
        let prompt = prompt.filter(|value| !js.is_undefined(value));
        let custom = prompt.is_some();
        let overlay = if let Some(prompt) = prompt {
            prompt
        } else if self.is(&setup.context, "instructions", "team")? {
            js.opt_get_static(&setup.team, "instructions")?
        } else {
            setup.instructions.clone()
        };
        let refresh = custom || self.flag(run, "refresh")?;
        let system = if refresh {
            self.system(owner, profile, (overlay.clone(), true))?
        } else {
            js.get_static(state, "system")?
        };
        let forced = if refresh && self.is(profile, "refresh", "forced")? {
            crate::js_glue::session::without_tools(js, &system)?
        } else {
            js.get_static(state, "forcedSystem")?
        };
        let own_format = self.is(run, "format", "invocation")?;
        let format = js.get_static(if own_format { invocation } else { definition }, "outputFormat")?;
        let request = self.h(
            "sessionRequest",
            &[
                definition.clone(),
                invocation.clone(),
                js.call_static(owner, "callConfig", std::slice::from_ref(invocation))?,
                request_facts::system(js, &system),
                request_facts::tools(js, &setup.model_tools)?,
                format.clone(),
                signal.clone(),
            ],
        )?;
        Ok(Model {
            request,
            format,
            forced,
            overlay,
        })
    }
    fn program(&self, setup: &Setup<J::Value>, memory: &J::Value) -> JsResult<J, Extras<J::Value>> {
        let js = self.js;
        let Setup {
            owner,
            definition,
            options,
            profile,
            ..
        } = setup;
        let compaction = self.compaction(owner, profile)?;
        let observation = if self.flag(profile, "observed")? {
            js.get_static(options, "observation")?
        } else {
            js.undefined()
        };
        let prepare = js.opt_get_static(&setup.config, "prepareTools")?;
        let programs = self.program_config([
            js.get_static(options, "experimentalPrograms")?,
            js.get_static(definition, "nativeTools")?,
            js.get_static(definition, "toolChoice")?,
            js.undefined(),
        ])?;
        let question = self.question(setup, &programs)?;
        let source = if self.is(&setup.context, "programSource", "static")? {
            js.undefined()
        } else {
            setup.source.clone()
        };
        let binding = if self.is(&setup.run, "memory", "bind")? {
            js.record_static(&[
                ("config", js.get_static(memory, "descriptor")?),
                ("agentId", js.get_static(definition, "id")?),
                ("conversationId", js.get_static(owner, "conversationId")?),
            ])?
        } else {
            js.undefined()
        };
        Ok(Extras {
            binding,
            observation,
            programs,
            prepare,
            compaction,
            question,
            source,
        })
    }
    fn question(&self, setup: &Setup<J::Value>, programs: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(programs) {
            return Ok(js.undefined());
        }
        let interactive = js.get_static(&setup.profile, "interactive")?;
        question::tool(
            js,
            &self.host,
            [interactive, self.broker(&setup.owner, &setup.profile)?],
        )
    }
    fn program_host(&self, d: &J::Value, frame: &Prepared<J::Value>) -> JsResult<J> {
        let js = self.js;
        js.record_static(&[
            ("question", frame.extras.question.clone()),
            ("binding", js.get_static(&frame.setup.state, "engine")?),
            ("generation", self.h("programGenerations", &[])?),
            ("source", self.bind(d, Self::source)?),
        ])
    }
    /// The slots of the run, and if it can discover skills, prepare tools or
    /// run programs.
    fn slots(&self, d: &J::Value, frame: &Prepared<J::Value>, memory: &J::Value) -> JsResult<J, (J::Value, [bool; 3])> {
        let js = self.js;
        let Prepared { setup, extras, ids, .. } = frame;
        let slots = self.h(
            "runSlots",
            &[
                d.clone(),
                ids.report.clone(),
                ids.parent.clone(),
                memory.clone(),
                extras.observation.clone(),
                self.broker(&setup.owner, &setup.profile)?,
                request_facts::owner_rules(js)?,
            ],
        )?;
        if !js.nullish(&setup.stream) && js.is_undefined(&js.get_static(&setup.stream, "events")?) {
            js.set_static(&slots, "publishEvents", &js.boolean(false))?;
        }
        let callbacks = self.callbacks(d, frame)?;
        if !callbacks.is_empty() {
            js.extend(&slots, &callbacks)?;
        }
        let sources = ["discoverSkills", "prepareToolSources", "programHost"]
            .map(|name| callbacks.iter().any(|(key, _)| *key == name));
        Ok((slots, sources))
    }
    /// The callbacks that this run needs. The host leaves the others undefined.
    fn callbacks(&self, d: &J::Value, frame: &Prepared<J::Value>) -> JsResult<J, Vec<(&'static str, J::Value)>> {
        let js = self.js;
        let Setup { profile, run, .. } = &frame.setup;
        let programs = !js.is_undefined(&frame.extras.programs);
        let callbacks: [(&'static str, bool, Transition<J>); 5] = [
            ("managedControl", self.flag(run, "managed")?, Self::control),
            ("captureRequestCatalog", programs, Self::catalog),
            ("discoverSkills", self.flag(run, "discovery")?, Self::skills_start),
            (
                "prepareToolSources",
                !js.is_undefined(&frame.extras.prepare),
                Self::tool_sources,
            ),
            ("maintain", !self.is(profile, "compaction", "disabled")?, Self::maintain),
        ];
        let mut fields = Vec::new();
        for (name, enabled, callback) in callbacks {
            if enabled {
                fields.push((name, self.bind(d, callback)?));
            }
        }
        if programs {
            fields.push(("programHost", self.program_host(d, frame)?));
        }
        Ok(fields)
    }
}
