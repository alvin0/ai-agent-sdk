mod compact;

use super::{Session, freeze, policy};
use crate::js_glue::{Js, JsResult, promise::promise};
use serde_json::{Value, json};

pub(super) const METHODS: &[&str] = &[
    "compact",
    "compactForRuntime",
    "prepareSkills",
    "clearPendingSkills",
    "releaseRun",
];

impl<J: Js> Session<J> {
    pub(super) fn lifecycle_method(&self, name: &'static str, args: &J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "releaseRun" => self.release(),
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
                let invocation = js.get_static(args, "0")?;
                let invocation = if runtime {
                    invocation
                } else {
                    self.default_options(invocation)?
                };
                self.compact(invocation, runtime)
            }
            "prepareSkills" => self.prepare_skills(js.get_static(args, "0")?, js.get_static(args, "1")?),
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

    fn signal(&self, invocation: Option<&J::Value>) -> JsResult<J> {
        let js = self.js;
        if let Some(invocation) = invocation {
            let signal = js.get_static(invocation, "signal")?;
            if !js.nullish(&signal) {
                return Ok(signal);
            }
        }
        js.get_static(&js.new_instance("AbortController", &[])?, "signal")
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
                "scope" => js.set_static(&self.get("lifecycle")?, "scope", &js.undefined())?,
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
                js.record_static(&[("opaqueErrors", js.boolean(true))])?,
            ],
        )
    }

    fn prepare_skills(&self, signal: J::Value, accounting: J::Value) -> JsResult<J> {
        let js = self.js;
        let control = js.record_static(&[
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
            if !js.is_undefined(&js.get_static(&lifecycle, "scope")?) {
                scope.wait_result(js.call_static(&lifecycle, "skills", &[])).await?;
            }
            Ok(js.undefined())
        })
    }

    pub(super) fn dispatch_compaction(&self, name: &str) -> JsResult<J> {
        let js = self.js;
        match name {
            "compactionTools" => self.compaction_tools(),
            _ => Err(js.error("Error", "Unknown JavaScript session method")),
        }
    }

    fn ledger(&self) -> JsResult<J> {
        let js = self.js;
        let runtime = self.runtime()?;
        let config = js.record_static(&[
            ("definition", self.get("definition")?),
            ("options", self.get("options")?),
            ("runtimeLimits", self.get("runtimeLimits")?),
            ("conversationId", self.get("currentConversationId")?),
        ])?;
        if !js.is_undefined(&runtime) {
            js.extend(&config, &[("runtime", runtime.clone())])?;
        }
        self.hook("createSessionLedger", &[config])
    }

    fn compaction_tools(&self) -> JsResult<J> {
        let js = self.js;
        let input = js.record_static(&[
            ("mode", js.get_static(&self.get("definition")?, "mode")?),
            ("tools", js.call_static(&self.owner()?, "effectiveCatalog", &[])?),
            ("history", self.get("history")?),
            ("broker", self.option("userInput")?),
            ("spillStore", self.spill_store()?),
        ])?;
        let catalog = self.hook("compactionModeCatalog", &[input])?;
        let visible = self.hook("modelToolCatalog", &[catalog, self.option("experimentalPrograms")?])?;
        let schemas = if js.nullish(&visible) {
            js.array(&[])?
        } else {
            js.call_static(&visible, "schemas", &[])?
        };
        let tools = js.get_static(&self.get("definition")?, "nativeTools")?;
        js.call_static(&schemas, "concat", &[tools])
    }
}
