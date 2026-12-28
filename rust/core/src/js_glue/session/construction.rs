mod catalogs;

use super::{Session, bound, policy};
use crate::js_glue::{Js, JsResult, Type};
use serde_json::Value;

// Session construction is synchronous. Keep the resources here until their
// owner is ready, without encoding each internal transition as a JSON effect.
pub(super) fn initialize<J: Js>(session: Session<J>, definition: J::Value, options: J::Value) -> JsResult<J> {
    let js = session.js;
    let owner = session.owner()?;
    let mode = js.get_static(&definition, "mode")?;
    let definition = session_definition(js, definition, &mode)?;
    let options = check_broker(js, &mode, &definition, options)?;
    js.set_static(&owner, "definition", &definition)?;
    let options = session.hook("normalizeSessionOptions", &[options])?;
    let mut init = Initializer {
        owner,
        session,
        options,
        definition,
        catalog: js.undefined(),
    };
    // normalizeSessionOptions has already admitted and frozen supplied limits.
    let limits = init.option("runtimeLimits")?;
    let limits = if js.nullish(&limits) {
        super::freeze(js, js.record(&[])?)?
    } else {
        limits
    };
    js.set_static(&init.owner, "runtimeLimits", &limits)?;
    let sections = if init.empty("contextSections")? {
        js.undefined()
    } else {
        init.session.hook(
            "sessionContextSections",
            &[init.definition.clone(), init.options.clone()],
        )?
    };
    js.set_static(&init.owner, "contextSections", &sections)?;
    let id = init.session.hook("conversationId", &[init.option("conversationId")?])?;
    js.set_static(&init.owner, "currentConversationId", &id)?;
    let history = init.option("history")?;
    let fresh = js.nullish(&history);
    let history = if fresh {
        let limits = init.option("historyLimits")?;
        let limits = if js.nullish(&limits) { js.undefined() } else { limits };
        init.session.construct("History", &[limits])?
    } else {
        history
    };
    js.set_static(&init.owner, "currentHistory", &history)?;
    let images = init.option("imageRetention")?;
    if !js.is_undefined(&images) {
        js.call_static(&history, "configureImageRetention", &[images])?;
    }
    init.configure()?;
    init.finish(fresh)?;
    Ok(js.undefined())
}

fn check_broker<J: Js>(js: J, mode: &J::Value, definition: &J::Value, options: J::Value) -> JsResult<J> {
    if js.equal(mode, &js.string("deep-human-in-loop")) {
        // The required broker check precedes all other option validation.
        let snapshot = crate::js_glue::sync_policy::overlay(js, options)?;
        if js.is_undefined(&js.get_static(&snapshot, "userInput")?) {
            let id = js.text(&js.get_static(definition, "id")?).unwrap_or_default();
            return Err(js.error(
                "TypeError",
                &format!("agent '{id}' requires a userInput broker in deep-human-in-loop mode"),
            ));
        }
        Ok(snapshot)
    } else {
        Ok(options)
    }
}

fn session_definition<J: Js>(js: J, definition: J::Value, mode: &J::Value) -> JsResult<J> {
    if matches!(js.text(mode).as_deref(), Some("basic" | "deep" | "deep-human-in-loop")) {
        return Ok(definition);
    }
    let copy = js.object()?;
    js.spread(&copy, definition)?;
    js.set_static(&copy, "mode", &js.string("basic"))?;
    Ok(copy)
}

struct Initializer<J: Js> {
    owner: J::Value,
    session: Session<J>,
    options: J::Value,
    definition: J::Value,
    catalog: J::Value,
}

impl<J: Js> Initializer<J> {
    // Only skip merging a normalized empty definition array with no
    // override. An explicit empty override still has its own semantics.
    fn empty(&self, field: &'static str) -> JsResult<J, bool> {
        let js = self.session.js;
        if !js.is_undefined(&self.option(field)?) {
            return Ok(false);
        }
        let values = js.get_static(&self.definition, field)?;
        Ok(js.is_array(&values)? && js.numeric(&js.get_static(&values, "length")?) == Some(0.0))
    }

    fn configure(&mut self) -> JsResult<J, ()> {
        let js = self.session.js;
        let skills = if self.empty("skills")? && js.is_undefined(&js.get_static(&self.definition, "skillIds")?) {
            js.undefined()
        } else {
            self.skill_catalog()?
        };
        self.session.set("skillCatalog", &skills)?;
        if !js.is_undefined(&skills) || !js.nullish(&self.option("team")?) || !self.empty("tools")? {
            self.catalog = self.tool_catalog()?;
        }
        let configured = self.program_configuration()?;
        js.set_static(&self.owner, "options", &configured)?;
        let lifecycle = self
            .session
            .construct("SessionLifecycle", std::slice::from_ref(&self.owner))?;
        js.set_static(&self.owner, "lifecycle", &lifecycle)?;
        self.session.set("catalog", &self.catalog)?;
        let programs = js.get_static(&configured, "experimentalPrograms")?;
        if !js.nullish(&programs) {
            self.session.hook(
                "validateNativeGrants",
                &[programs.clone(), js.get_static(&self.definition, "nativeTools")?],
            )?;
        }
        let choice = js.get_static(&self.definition, "toolChoice")?;
        if matches!(js.type_of(&choice), Type::Object | Type::Null) {
            self.session
                .hook("modelToolCatalog", &[self.session.get("catalog")?, programs, choice])?;
        }
        Ok(())
    }

    fn finish(&self, fresh: bool) -> JsResult<J, ()> {
        let session = &self.session;
        let js = session.js;
        let raw = self.option("memory")?;
        let spec = js.get_static(&self.definition, "memory")?;
        let memory = if js.is_undefined(&raw) {
            session.construct("AgentMemory", &[js.get_static(&spec, "seed")?, spec.clone()])?
        } else {
            let class = js.get_static(&session.hooks, "AgentMemory")?;
            if js.is_instance(&raw, &class)? {
                raw
            } else {
                js.call_static(&class, "fromSnapshot", &[raw, spec.clone()])?
            }
        };
        session.set("currentMemory", &memory)?;
        if !fresh {
            session.hook(
                "captureResumedObjective",
                &[
                    memory,
                    session.get("currentHistory")?,
                    js.get_static(&spec, "autoCaptureObjective")?,
                ],
            )?;
        }
        session.configure_compactor()?;
        self.bind()?;
        if !js.nullish(&self.option("team")?) {
            self.attach()?;
        }
        Ok(())
    }

    fn program_configuration(&mut self) -> JsResult<J> {
        let js = self.session.js;
        let key = "experimentalCodeMode";
        let flag = self.option(key)?;
        let flag = if js.nullish(&flag) {
            js.get(&self.definition, key)?
        } else {
            flag
        };
        if !js.truthy(&flag) && js.is_undefined(&self.option("experimentalPrograms")?) {
            return Ok(self.options.clone());
        }
        let configured = self.session.hook(
            "sessionCodeMode",
            &[self.definition.clone(), self.options.clone(), self.catalog.clone()],
        )?;
        self.catalog = js.get_static(&configured, "catalog")?;
        js.get_static(&configured, "options")
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn attach(&self) -> JsResult<J, ()> {
        let session = &self.session;
        let js = session.js;
        let team = js.get_static(&self.option("team")?, "team")?;
        let options = session.hook("teamAttachmentOptions", std::slice::from_ref(&self.options))?;
        js.call_static(&team, "attach", &[self.owner.clone(), options])?;
        Ok(())
    }

    fn option(&self, key: &'static str) -> JsResult<J> {
        self.session.js.get_static(&self.options, key)
    }

    fn bind(&self) -> JsResult<J, ()> {
        let session = &self.session;
        let options = session.js.record_static(&[
            ("compact", session.bind("compactForRuntime", &[])?),
            ("onConfigure", session.bind("configureCompactor", &[])?),
        ])?;
        session.hook(
            "attachRuntimeSession",
            &[
                self.owner.clone(),
                session.get("openHandle")?,
                session.bind("openPending", &[])?,
                options,
            ],
        )?;
        Ok(())
    }
}

pub(super) fn resume<J: Js>(js: J, hooks: &J::Value, args: &J::Value) -> JsResult<J> {
    let [create, definition, options, restore] = js.read_slots(args, ["0", "1", "2", "3"])?;
    let snapshot = js.get_static(&options, "snapshot")?;
    let runtime = js.object()?;
    js.copy_except(&runtime, &options, &["snapshot"])?;
    let mut conversation = js.undefined();
    let mut history = js.undefined();
    let mut memory = js.undefined();
    let mut session = js.undefined();
    policy(js, "sessionResume", &Value::Null, |step, _| {
        match step {
            "validate" => {
                let validate = js.get_static(hooks, "validateSessionSnapshot")?;
                js.invoke(
                    &validate,
                    &js.undefined(),
                    &[
                        snapshot.clone(),
                        js.get_static(&definition, "id")?,
                        js.get_static(&js.get_static(&definition, "skillOptions")?, "maxSkills")?,
                    ],
                )?;
            }
            "conversation" => conversation = js.get_static(&snapshot, "conversationId")?,
            "history" => {
                history = js.call_static(
                    &js.get_static(hooks, "History")?,
                    "fromSnapshot",
                    &[
                        js.get_static(&snapshot, "history")?,
                        js.get_static(&runtime, "historyLimits")?,
                        js.get_static(&runtime, "imageRetention")?,
                    ],
                )?
            }
            "memory" => {
                memory = js.call_static(
                    &js.get_static(hooks, "AgentMemory")?,
                    "fromSnapshot",
                    &[
                        js.get_static(&snapshot, "memory")?,
                        js.get_static(&definition, "memory")?,
                    ],
                )?
            }
            "create" => {
                let input = js.object()?;
                js.spread(&input, runtime.clone())?;
                js.set_static(&input, "conversationId", &conversation)?;
                js.set_static(&input, "history", &history)?;
                js.set_static(&input, "memory", &memory)?;
                session = js.invoke(&create, &js.undefined(), &[input])?;
            }
            "activations" => {
                js.invoke(&restore, &js.undefined(), std::slice::from_ref(&session))?;
            }
            _ => return Err(js.error("Error", "Unknown session resume effect")),
        }
        Ok(Value::Null)
    })?;
    Ok(session)
}

// Empty sessions have no queued input or idle waiters. Defer their callback
// graphs until the first consumer, retaining one instance across resets.
impl<J: Js> Session<J> {
    pub(super) fn input_state(&self) -> JsResult<J> {
        let input = self.get("inputState")?;
        if !self.js.is_undefined(&input) {
            return Ok(input);
        }
        let options = self.js.record_static(&[
            ("history", self.bind("compactionHistory", &[])?),
            ("historyLimits", self.bind("historyLimits", &[])?),
            ("isRunning", self.bind("running", &[])?),
        ])?;
        let input = self.construct("SessionInputState", &[options])?;
        self.set("inputState", &input)?;
        Ok(input)
    }

    pub(super) fn idle_state(&self) -> JsResult<J> {
        let idle = self.get("idleState")?;
        if !self.js.is_undefined(&idle) {
            return Ok(idle);
        }
        let idle = self.construct("SessionIdleState", &[bound(self.js, &self.state, "running", &[])?])?;
        self.set("idleState", &idle)?;
        Ok(idle)
    }
}
