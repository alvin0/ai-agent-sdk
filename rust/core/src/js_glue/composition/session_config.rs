use crate::js_glue::{Js, JsResult, callback::bind_callback, session::freeze};
use crate::run_engine::agent::options::{MemorySelection, WorkLimit};

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    Configuration {
        js,
        host: js.get(args, "0")?,
        definition: js.get(args, "1")?,
        context: js.get(args, "3")?,
        hooks: js.get(args, "4")?,
    }
    .open(js.get(args, "2")?)
}

struct Configuration<J: Js> {
    js: J,
    host: J::Value,
    definition: J::Value,
    context: J::Value,
    hooks: J::Value,
}

impl<J: Js> Configuration<J> {
    fn open(&self, raw_options: J::Value) -> JsResult<J> {
        let js = self.js;
        let snapshot = js.get(&self.context, "snapshot")?;
        let team = js.get(&self.context, "team")?;
        js.call(&js.get(&self.host, "operations")?, "assertActive", &[])?;
        let prepared = js.get(&self.context, "preparedTeamOptions")?;
        let options = if js.nullish(&prepared) {
            hook(js, &self.hooks, "captureRuntimeSessionOptions", &[raw_options])?
        } else {
            prepared.clone()
        };
        let legacy = js.get(&self.definition, "legacy")?;
        if js.is_undefined(&prepared) {
            assert_identity(js, &self.hooks, (&legacy, &options), None)?;
        }
        let memory = self.memory(&options, &snapshot)?;
        let (sources, ids) = self.sources(&options)?;
        let limits = js.get(&options, "runtimeLimits")?;
        let rest = js.object()?;
        js.copy_except(&rest, &limits, &WorkLimit::ORDER.map(option_key))?;
        let selected = select(js, &legacy, &limits)?;
        let shared = self.shared(&options, ids)?;
        self.apply_limits(&shared, (&options, &rest), team)?;
        let session = self.create_session(&selected, &options, (shared, &snapshot))?;
        let binding = self.model_binding()?;
        self.bind_session(&legacy, (&session, &binding), [options, rest, sources, memory])?;
        js.record(&[
            ("session", session),
            ("observerTimeoutMs", js.opt_get(&limits, "observerTimeoutMs")?),
        ])
    }

    fn memory(&self, options: &J::Value, snapshot: &J::Value) -> JsResult<J> {
        let js = self.js;
        let memory = js.get(options, "memory")?;
        let enabled = !js.equal(&memory, &js.boolean(false));
        let setting = (!js.nullish(&memory)).then_some(enabled);
        let memory = match MemorySelection::select(setting) {
            MemorySelection::Disabled => js.undefined(),
            MemorySelection::Definition => js.get(&self.definition, "memory")?,
            MemorySelection::Session => memory,
        };
        if !js.is_undefined(snapshot) {
            hook(
                js,
                &self.hooks,
                "validateMemoryResumeBinding",
                &[snapshot.clone(), memory.clone()],
            )?;
        }
        Ok(memory)
    }

    fn sources(&self, options: &J::Value) -> JsResult<J, (J::Value, J::Value)> {
        let js = self.js;
        let sources = concatenate(
            js,
            js.get(&self.definition, "toolSources")?,
            js.get(options, "toolSources")?,
        )?;
        let ids = js.call(
            &sources,
            "map",
            &[js.function(move |[source, _, _]| js.get(&source, "id"))?],
        )?;
        hook(
            js,
            &self.hooks,
            "assertCapabilityIdentityNamespace",
            &[
                js.string("TOOL_SOURCE_ID_CONFLICT"),
                js.string("tool-source-id"),
                ids.clone(),
            ],
        )?;
        let sources = freeze(js, sources)?;
        Ok((sources, ids))
    }

    fn shared(&self, options: &J::Value, ids: J::Value) -> JsResult<J> {
        let js = self.js;
        let shared = js.record(&[
            ("registry", js.get(&self.host, "registry")?),
            ("observation", js.get(&self.host, "observation")?),
            ("observationResource", js.get(&self.host, "resource")?),
        ])?;
        js.call(
            &js.global_value("Reflect")?,
            "set",
            &[shared.clone(), js.get(&self.hooks, "codeModeSourceIds")?, ids],
        )?;
        copy_defined(
            js,
            &shared,
            options,
            &[
                "tools",
                "skills",
                "skillCwd",
                "userInput",
                "approvals",
                "experimentalCodeMode",
                "experimentalPrograms",
                "interceptors",
                "contextSections",
                "hooks",
                "usagePolicy",
                "historyLimits",
                "imageRetention",
                "toolErrorRendering",
                "spillStore",
                "strictSkillCandidates",
                "onSkillDiagnostic",
            ],
        )?;
        Ok(shared)
    }

    fn apply_limits(
        &self,
        shared: &J::Value,
        (options, rest): (&J::Value, &J::Value),
        team: J::Value,
    ) -> JsResult<J, ()> {
        let js = self.js;
        js.spread(
            shared,
            hook(
                js,
                &self.hooks,
                "managedLifecycleOptions",
                &[
                    js.get(&self.definition, "lifecycleHooks")?,
                    js.get(options, "lifecycleHooks")?,
                ],
            )?,
        )?;
        copy_defined(
            js,
            shared,
            options,
            &["ledgerLimits", "eventBufferLimits", "compaction"],
        )?;
        set_defined(js, shared, "team", team)?;
        let keys = js.call(&js.global_value("Object")?, "keys", std::slice::from_ref(rest))?;
        if !js.equal(&js.get(&keys, "length")?, &js.number(0.0)) {
            js.set(shared, "runtimeLimits", rest)?;
        }
        Ok(())
    }

    fn create_session(
        &self,
        selected: &J::Value,
        options: &J::Value,
        (shared, snapshot): (J::Value, &J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let method = if js.is_undefined(snapshot) {
            copy_defined(js, &shared, options, &["conversationId"])?;
            "createSession"
        } else {
            js.set(&shared, "snapshot", snapshot)?;
            "resumeSession"
        };
        let session = js.call(selected, method, &[shared])?;
        let lifecycle = js.get(&session, "lifecycle")?;
        if !js.is_undefined(&js.get(&lifecycle, "registry")?) {
            js.call(
                &js.get(&session, "lifecycle")?,
                "trackIn",
                &[js.get(&self.host, "sessionLifecycles")?],
            )?;
        }
        Ok(session)
    }

    fn model_binding(&self) -> JsResult<J> {
        let js = self.js;
        let model = js.get(&self.definition, "model")?;
        let binding = js.record(&[
            ("provider", js.get(&model, "provider")?),
            ("model", js.get(&js.get(&self.definition, "model")?, "id")?),
            (
                "oneShot",
                js.boolean(js.equal(&js.get(&self.context, "oneShot")?, &js.boolean(true))),
            ),
        ])?;
        set_defined(js, &binding, "reasoningEffort", js.get(&self.definition, "effort")?)?;
        copy_defined(js, &binding, &self.definition, &["maxTokens"])?;
        Ok(binding)
    }

    fn bind_session(
        &self,
        legacy: &J::Value,
        (session, binding): (&J::Value, &J::Value),
        [options, limits, sources, memory]: [J::Value; 4],
    ) -> JsResult<J, ()> {
        let js = self.js;
        let hooks = &self.hooks;
        let logger = bind_callback(js, &self.host, move |[host, correlation, _]| {
            js.call(
                &js.get(&host, "observation")?,
                "correlatedLogger",
                &[correlation, js.record(&[("scope", js.string("sdk.agent.run"))])?],
            )
        })?;
        js.set(binding, "logger", &logger)?;
        if !js.is_undefined(&js.get(&js.get(session, "lifecycle")?, "registry")?) {
            js.set(binding, "lifecycleTracker", &js.get(&self.host, "sessionLifecycles")?)?;
        }
        copy_defined(js, binding, &options, &["spillStore"])?;
        if !js.equal(&js.get(&sources, "length")?, &js.number(0.0)) {
            let adapter = js.function5(move |[snapshot, sources, signal, logger, occupied]| {
                js.invoke(&snapshot, &js.undefined(), &[sources, signal, logger, occupied])
            })?;
            let prepare = js.bind_private(
                &adapter,
                &[js.undefined(), js.get(hooks, "snapshotToolSources")?, sources],
            )?;
            js.set(binding, "prepareTools", &prepare)?;
        }
        if !js.is_undefined(&memory) {
            let persistence = hook(
                js,
                hooks,
                "createRuntimeMemoryPersistence",
                &[
                    memory.clone(),
                    js.get(legacy, "id")?,
                    js.get(&limits, "memoryOperationTimeoutMs")?,
                ],
            )?;
            js.set(binding, "memory", &persistence)?;
            let owned = js.record(&[
                ("binding", memory),
                ("timeoutMs", js.get(&limits, "memoryOperationTimeoutMs")?),
            ])?;
            js.set(binding, "ownedMemoryStore", &owned)?;
        }
        hook(
            js,
            hooks,
            "configureRuntimeSessionModel",
            &[session.clone(), binding.clone()],
        )?;
        Ok(())
    }
}

fn option_key(limit: WorkLimit) -> &'static str {
    match limit {
        WorkLimit::Steps => "maxSteps",
        WorkLimit::ToolCalls => "maxToolCalls",
    }
}

fn select<J: Js>(js: J, legacy: &J::Value, limits: &J::Value) -> JsResult<J> {
    // The first present override selects a derived agent. Its getters are read again in order.
    for limit in WorkLimit::ORDER {
        if !js.is_undefined(&js.opt_get(limits, option_key(limit))?) {
            let overrides = work_overrides(js, limits)?;
            return js.call(legacy, "with", &[overrides]);
        }
    }
    Ok(legacy.clone())
}

fn work_overrides<J: Js>(js: J, limits: &J::Value) -> JsResult<J> {
    let overrides = js.object()?;
    for limit in WorkLimit::ORDER {
        let key = option_key(limit);
        if !js.is_undefined(&js.get(limits, key)?) {
            let field = match limit {
                WorkLimit::Steps => "maxTurns",
                WorkLimit::ToolCalls => "maxToolCalls",
            };
            js.define(&overrides, field, &js.get(limits, key)?)?;
        }
    }
    Ok(overrides)
}

pub(super) fn assert_identity<J: Js>(
    js: J,
    hooks: &J::Value,
    (legacy, options): (&J::Value, &J::Value),
    names: Option<J::Value>,
) -> JsResult<J> {
    let facts = js.record(&[
        (
            "tools",
            concatenate(js, js.get(legacy, "tools")?, js.get(options, "tools")?)?,
        ),
        ("nativeTools", js.get(legacy, "nativeTools")?),
        (
            "skills",
            concatenate(js, js.get(legacy, "skills")?, js.get(options, "skills")?)?,
        ),
    ])?;
    if !js.is_undefined(&js.get(legacy, "skillIds")?) {
        js.define(&facts, "allowedSkillIds", &js.get(legacy, "skillIds")?)?;
    }
    if let Some(names) = names {
        js.define(&facts, "additionalToolNames", &names)?;
    }
    hook(js, hooks, "assertAgentIdentitySnapshot", &[facts])
}

fn concatenate<J: Js>(js: J, first: J::Value, second: J::Value) -> JsResult<J> {
    let from = |value| js.call(&js.global_value("Array")?, "from", &[value]);
    let result = from(first)?;
    if js.nullish(&second) {
        return Ok(result);
    }
    js.call(&result, "concat", &[from(second)?])
}

pub(super) fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

pub(super) fn set_defined<J: Js>(js: J, target: &J::Value, key: &str, value: J::Value) -> JsResult<J, ()> {
    if !js.is_undefined(&value) {
        js.define(target, key, &value)?;
    }
    Ok(())
}

pub(super) fn copy_defined<J: Js>(js: J, target: &J::Value, source: &J::Value, keys: &[&str]) -> JsResult<J, ()> {
    js.copy_defined(target, source, keys)
}
