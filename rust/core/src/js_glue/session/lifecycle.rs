mod compact;

use super::{Session, freeze, policy};
use crate::js_glue::{
    Js, JsResult,
    promise::{Deferred, promise, settle},
};
use serde_json::{Value, json};

pub(super) const METHODS: &[&str] = &[
    "reset",
    "close",
    "compact",
    "compactForRuntime",
    "prepareSkills",
    "clearPendingSkills",
    "releaseRun",
    "observeLifecycle",
    "notifyLifecycle",
];

impl<J: Js> Session<J> {
    pub(super) fn lifecycle_method(&self, name: &'static str, args: &J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "reset" => self.reset(),
            "releaseRun" => self.release(),
            "close" => {
                let deferred = Deferred::new(js)?;
                let result = self.admit("close").and_then(|()| self.end_lifecycle("close"));
                settle(js, &deferred.resolve, &deferred.reject, result);
                Ok(deferred.promise)
            }
            "observeLifecycle" => self.observe(js.get(args, "0")?),
            "notifyLifecycle" => js.opt_call(&self.get("options")?, "onEvent", &[js.get(args, "0")?]),
            "clearPendingSkills" => {
                self.set("pendingSkillActivations", &freeze(js, js.array(&[])?)?)?;
                Ok(js.undefined())
            }
            _ => {
                let session = self.clone();
                let args = args.clone();
                let task = move || session.lifecycle_task(name, &args);
                promise(js, |scope| async move { scope.wait_result(task()).await })
            }
        }
    }

    fn lifecycle_task(&self, name: &str, args: &J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "compact" | "compactForRuntime" => {
                let runtime = name == "compactForRuntime";
                let invocation = js.get(args, "0")?;
                let invocation = if runtime {
                    invocation
                } else {
                    self.default_options(invocation)?
                };
                self.compact(invocation, runtime)
            }
            "prepareSkills" => self.prepare_skills(js.get(args, "0")?, js.get(args, "1")?),
            _ => Err(js.error("Error", "Unknown async session operation")),
        }
    }

    fn admit(&self, operation: &str) -> JsResult<J, ()> {
        let js = self.js;
        let active = js.truthy(&self.get("active")?);
        policy(
            js,
            "sessionAdmit",
            &json!({"name": operation, "active": active}),
            |_, _| Ok(Value::Null),
        )
    }

    fn quiet(&self, pending: J::Value) -> JsResult<J> {
        let js = self.js;
        let ignore = js.function(move |_| Ok(js.undefined()))?;
        js.call(&pending, "catch", &[ignore])?;
        Ok(js.undefined())
    }

    fn observe(&self, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let pending = js.call(&js.global_value("Promise")?, "resolve", &[])?;
        let observed = js.call(&pending, "then", &[self.bind("notifyLifecycle", &[event])?])?;
        self.quiet(observed)
    }

    fn signal(&self, invocation: Option<&J::Value>) -> JsResult<J> {
        let js = self.js;
        if let Some(invocation) = invocation {
            let signal = js.get(invocation, "signal")?;
            if !js.nullish(&signal) {
                return Ok(signal);
            }
        }
        js.get(&js.new_instance("AbortController", &[])?, "signal")
    }

    fn end_lifecycle(&self, kind: &str) -> JsResult<J> {
        let js = self.js;
        let lifecycle = self.get("lifecycle")?;
        if js.is_undefined(&js.get(&lifecycle, "registry")?) {
            return js.call(&lifecycle, "end", &[js.string(kind), js.undefined()]);
        }
        let scope = js.call(
            &lifecycle,
            "createScope",
            &[self.signal(None)?, self.bind("observeLifecycle", &[])?],
        )?;
        js.call(&lifecycle, "end", &[js.string(kind), scope])
    }

    fn reset(&self) -> JsResult<J> {
        let js = self.js;
        policy(js, "sessionReset", &Value::Null, |step, _| self.reset_step(step))?;
        Ok(js.undefined())
    }

    fn reset_step(&self, step: &str) -> JsResult<J, Value> {
        let js = self.js;
        match step {
            "active" => return Ok(Value::Bool(js.truthy(&self.get("active")?))),
            "assertOpen" => {
                js.call(&self.get("lifecycle")?, "assertOpen", &[])?;
            }
            "hasRegistry" => {
                return Ok(Value::Bool(
                    !js.is_undefined(&js.get(&self.get("lifecycle")?, "registry")?),
                ));
            }
            "end" => {
                self.quiet(self.end_lifecycle("reset")?)?;
            }
            "conversation" => self.put("currentConversationId", &self.hook("newConversationId", &[])?)?,
            "history" => self.put(
                "currentHistory",
                &self.construct("History", &[self.option("historyLimits")?])?,
            )?,
            "imageRetention" => {
                if !js.is_undefined(&self.option("imageRetention")?) {
                    js.call(
                        &self.get("currentHistory")?,
                        "configureImageRetention",
                        &[self.option("imageRetention")?],
                    )?;
                }
            }
            "memory" => {
                let definition = self.get("definition")?;
                let seed = js.get(&js.get(&definition, "memory")?, "seed")?;
                self.set(
                    "currentMemory",
                    &self.construct("AgentMemory", &[seed, js.get(&definition, "memory")?])?,
                )?;
            }
            "input" => {
                self.release_if_open("inputState", "reset")?;
            }
            "skills" => {
                self.set("pendingSkillActivations", &freeze(js, js.array(&[])?)?)?;
                let catalog = self.get("skillCatalog")?;
                if !js.nullish(&catalog) {
                    js.call(&catalog, "clearActivations", &[])?;
                }
            }
            "compactor" => {
                js.call(&self.state, "configureCompactor", &[])?;
            }
            _ => return Err(js.error("Error", "Unknown session reset effect")),
        }
        Ok(Value::Null)
    }

    fn release_if_open(&self, field: &str, method: &str) -> JsResult<J, ()> {
        let state = self.get(field)?;
        if !self.js.is_undefined(&state) {
            self.js.call(&state, method, &[])?;
        }
        Ok(())
    }

    fn release(&self) -> JsResult<J> {
        let js = self.js;
        policy(js, "sessionRelease", &Value::Null, |step, _| {
            match step {
                "drain" => {
                    self.release_if_open("inputState", "drainInjections")?;
                }
                "unbind" => {
                    self.hook("bindModelRequestBoundary", &[self.get("currentHistory")?])?;
                    self.hook("bindQueuedInput", &[self.get("currentHistory")?])?;
                }
                "round" => {
                    self.release_if_open("inputState", "releaseRound")?;
                }
                "scope" => js.set(&self.get("lifecycle")?, "scope", &js.undefined())?,
                "active" => {
                    self.set("active", &js.boolean(false))?;
                    self.put("activeAdditionalInstructions", &js.undefined())?;
                    self.set("activeInvocation", &js.undefined())?;
                    self.set("activeRuntimeCatalog", &js.undefined())?;
                }
                "skillLogger" => self.maybe_bind("skillCatalog", "bindSkillProviderLogger", js.undefined())?,
                "compactionAccounting" => self.maybe_bind("compactor", "bindCompactionAccounting", js.undefined())?,
                "idle" => {
                    self.release_if_open("idleState", "release")?;
                }
                _ => return Err(js.error("Error", "Unknown session release effect")),
            }
            Ok(Value::Null)
        })?;
        Ok(js.undefined())
    }

    fn maybe_bind(&self, property: &str, hook: &str, binding: J::Value) -> JsResult<J, ()> {
        if !self.js.is_undefined(&self.get(property)?) {
            self.hook(hook, &[self.get(property)?, binding])?;
        }
        Ok(())
    }

    fn task(&self, name: &str, input: J::Value, callbacks: J::Value) -> JsResult<J> {
        let js = self.js;
        self.hook(
            "agentDefinitionTask",
            &[
                js.string(name),
                input,
                callbacks,
                js.record(&[("opaqueErrors", js.boolean(true))])?,
            ],
        )
    }

    fn prepare_skills(&self, signal: J::Value, accounting: J::Value) -> JsResult<J> {
        let js = self.js;
        let control = js.record(&[
            ("skillLookup", self.bind("skillLookup", &[])?),
            ("clearPending", self.bind("clearPendingSkills", &[])?),
            ("signal", signal),
            ("accounting", accounting),
        ])?;
        let pending = self.hook(
            "prepareSkills",
            &[
                self.get("definition")?,
                self.get("skillCatalog")?,
                self.get("pendingSkillActivations")?,
                control,
            ],
        );
        let session = self.clone();
        promise(js, |scope| async move {
            scope.wait_result(pending).await?;
            let lifecycle = session.get("lifecycle")?;
            if !js.is_undefined(&js.get(&lifecycle, "scope")?) {
                scope.wait_result(js.call(&lifecycle, "skills", &[])).await?;
            }
            Ok(js.undefined())
        })
    }

    pub(super) fn dispatch_compaction(&self, name: &str) -> JsResult<J> {
        let js = self.js;
        match name {
            "activeConfig" => js.call(&self.state, "callConfig", &[self.get("activeInvocation")?]),
            "compactionHistory" => self.get("currentHistory"),
            "compactionSystem" => js.call(
                &self.state,
                "systemInstructions",
                &[self.get("activeAdditionalInstructions")?],
            ),
            "compactionMemory" => self.get("currentMemory"),
            "compactionLifecycle" => js.get(&self.get("lifecycle")?, "scope"),
            "compactionTools" => self.compaction_tools(),
            "configureCompactor" => self.configure_compactor(),
            "createLedger" => self.ledger(),
            _ => Err(js.error("Error", "Unknown JavaScript session method")),
        }
    }

    fn ledger(&self) -> JsResult<J> {
        let js = self.js;
        let runtime = self.runtime()?;
        let config = js.record(&[
            ("definition", self.get("definition")?),
            ("options", self.get("options")?),
            ("runtimeLimits", self.get("runtimeLimits")?),
            ("conversationId", self.get("currentConversationId")?),
        ])?;
        if !js.is_undefined(&runtime) {
            js.define(&config, "runtime", &runtime)?;
        }
        self.hook("createSessionLedger", &[config])
    }

    pub(super) fn configure_compactor(&self) -> JsResult<J> {
        let js = self.js;
        let configured = super::compactor::resolve(self)?;
        if js.equal(&configured, &js.boolean(false)) {
            self.set("compactor", &js.undefined())?;
            return Ok(js.undefined());
        }
        self.install_compactor(configured)
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn install_compactor(&self, configured: J::Value) -> JsResult<J> {
        let js = self.js;
        let config = js.record(&[
            ("options", self.get("options")?),
            ("definition", self.get("definition")?),
            ("lifecycle", self.bind("compactionLifecycle", &[])?),
            ("config", self.bind("activeConfig", &[])?),
            ("history", self.bind("compactionHistory", &[])?),
            ("system", self.bind("compactionSystem", &[])?),
            ("memory", self.bind("compactionMemory", &[])?),
            ("tools", self.bind("compactionTools", &[])?),
        ])?;
        self.set(
            "compactor",
            &super::compactor::create(js, &self.hooks, config, configured)?,
        )?;
        Ok(js.undefined())
    }

    fn compaction_tools(&self) -> JsResult<J> {
        let js = self.js;
        let input = js.record(&[
            ("mode", js.get(&self.get("definition")?, "mode")?),
            ("tools", js.call(&self.owner()?, "effectiveCatalog", &[])?),
            ("history", self.get("history")?),
            ("broker", self.option("userInput")?),
            ("spillStore", self.spill_store()?),
        ])?;
        let catalog = self.hook("compactionModeCatalog", &[input])?;
        let visible = self.hook("modelToolCatalog", &[catalog, self.option("experimentalPrograms")?])?;
        let schemas = if js.nullish(&visible) {
            js.array(&[])?
        } else {
            js.call(&visible, "schemas", &[])?
        };
        let tools = js.get(&self.get("definition")?, "nativeTools")?;
        js.call(&schemas, "concat", &[tools])
    }
}
