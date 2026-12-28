mod run;

use super::{Hooks, Js, JsResult};

#[derive(Clone)]
pub(super) struct Session<J: Js> {
    pub(super) hooks: Hooks<J>,
    pub(super) state: J::Value,
}

pub(super) fn create<J: Js>(hooks: Hooks<J>, owner: J::Value, session: J::Value) -> JsResult<J> {
    let js = hooks.js;
    js.set_static(&owner, "source", &js.string("startup"))?;
    let inbox = hooks.api("lifecycleInbox", &[])?;
    let reference = crate::js_glue::engine_handles::session_reference(js, &session)?;
    let config = js.get_static(&js.get_static(&session, "options")?, "lifecycleHooks")?;
    let registry = if js.is_undefined(&config) {
        js.undefined()
    } else {
        let registry = js.construct(&js.get_static(&hooks.api, "LifecycleRegistry")?, &[config])?;
        hooks.map("owners", "set", &[session, owner.clone()])?;
        registry
    };
    let state = js.record_static(&[
        ("inbox", inbox),
        ("owner", owner),
        ("reference", reference),
        ("registry", registry.clone()),
        ("closed", js.boolean(false)),
        ("reported", js.new_instance("Set", &[])?),
    ])?;
    // One private capability retains the session. Do not manufacture ten
    // bound functions per owner just to dispatch a method once on close.
    let invoke = hooks.method(&state, |hooks, state, [method, params, _]| {
        let js = hooks.js;
        let name = js.text(&method).unwrap_or_default();
        let mut values = js.elements(&params)?.into_iter();
        let args = std::array::from_fn(|_| values.next().unwrap_or_else(|| js.undefined()));
        Session { hooks, state }.call(&name, args)
    })?;
    js.record_static(&[("registry", registry), ("invoke", invoke)])
}

impl<J: Js> Session<J> {
    fn call(&self, name: &str, [first, second, third]: [J::Value; 3]) -> JsResult<J> {
        let js = self.hooks.js;
        match name {
            "trackIn" => self.set("tracker", first),
            "assertOpen" => self.assert_open(),
            "createScope" => self.create_scope(first, second, third),
            "begin" => self.begin(first, second, third),
            "prompt" => self.prompt(first),
            "inspectStoredPrompts" => self.inspect(),
            "skills" => self.skills(),
            "task" => self.task(first, second, third),
            "finishRun" => self.finish(first, second, third),
            "end" => self.end(first, second),
            _ => Err(js.error("TypeError", "Unknown hook session method")),
        }
    }

    pub(super) fn get(&self, key: &str) -> JsResult<J> {
        self.hooks.js.get(&self.state, key)
    }

    pub(super) fn set(&self, key: &str, value: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        js.set(&self.state, key, &value)?;
        Ok(js.undefined())
    }

    pub(super) fn deref(&self) -> JsResult<J> {
        self.hooks.js.call_static(&self.get("reference")?, "deref", &[])
    }

    pub(super) fn scope(&self) -> JsResult<J> {
        self.hooks.js.get_static(&self.get("owner")?, "scope")
    }

    fn assert_open(&self) -> JsResult<J> {
        self.hooks.api(
            "agentPolicy",
            &[self.hooks.js.string("hookLifecycleOpen"), self.get("closed")?],
        )
    }

    fn create_scope(&self, signal: J::Value, emit: J::Value, accounting: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        if js.is_undefined(&self.get("registry")?) {
            return Ok(js.undefined());
        }
        let session = self.deref()?;
        let holder = js.object()?;
        let output = holder.clone();
        let host = self.clone();
        self.hooks.policy("hookLifecycleScope", js.null(), move |step, peer| {
            let step = js.text(&step).unwrap_or_default();
            Ok(match step.as_str() {
                "available" => js.boolean(!js.is_undefined(&host.get("registry")?) && !js.is_undefined(&session)),
                "role" => js.opt_get_static(&js.get_static(&js.get_static(&session, "options")?, "team")?, "role")?,
                _ => {
                    let identity = identity(js, &session, &accounting, js.truthy(&peer))?;
                    let options = host.scope_options(emit.clone(), &accounting)?;
                    let scope = host.construct_scope(identity, signal.clone(), options)?;
                    js.set_static(&output, "scope", &scope)?;
                    js.null()
                }
            })
        })?;
        js.get_static(&holder, "scope")
    }

    fn scope_options(&self, emit: J::Value, accounting: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let logger = if js.nullish(accounting) {
            js.undefined()
        } else {
            js.get_static(&js.get_static(accounting, "modelInvocation")?, "logger")?
        };
        let output = js.record_static(&[("emit", emitter(js, emit)?), ("inbox", self.get("inbox")?)])?;
        if !js.is_undefined(accounting) {
            js.define(&output, "accounting", accounting)?;
        }
        if !js.is_undefined(&logger) {
            js.define(&output, "logger", &logger)?;
        }
        Ok(output)
    }

    pub(super) fn construct_scope(&self, identity: J::Value, signal: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        js.construct(
            &js.get_static(&self.hooks.api, "LifecycleScope")?,
            &[self.get("registry")?, identity, signal, options],
        )
    }

    fn prompt(&self, message: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let host = self.clone();
        super::promise(js, |job| async move {
            let scope = host.scope()?;
            if js.is_undefined(&scope) {
                Ok(message)
            } else {
                job.wait_result(host.hooks.api("submitPrompt", &[scope, message])).await
            }
        })
    }

    fn inspect(&self) -> JsResult<J> {
        let js = self.hooks.js;
        let state = (self.scope()?, self.deref()?);
        let effects = self.hooks.effects(
            state,
            &["available", "inspect", "capture"],
            |hooks, (scope, session), name, _| {
                let js = hooks.js;
                match name {
                    "available" => inspect_available(js, &scope, &session),
                    "inspect" => hooks.api(
                        "inspectPendingPrompts",
                        &[
                            scope.clone(),
                            js.get_static(&session, "history")?,
                            js.get_static(&scope, "signal")?,
                        ],
                    ),
                    _ => hooks.api(
                        "captureResumedObjective",
                        &[
                            js.get_static(&session, "memory")?,
                            js.get_static(&session, "history")?,
                            js.get_static(
                                &js.get_static(&js.get_static(&session, "definition")?, "memory")?,
                                "autoCaptureObjective",
                            )?,
                        ],
                    ),
                }
            },
        )?;
        self.hooks.task("hookLifecycleInspect", js.object()?, effects)
    }
}

pub(super) fn emitter<J: Js>(js: J, emit: J::Value) -> JsResult<J> {
    if js.nullish(&emit) {
        js.function(move |_| Ok(js.undefined()))
    } else {
        Ok(emit)
    }
}

fn identity<J: Js>(js: J, session: &J::Value, accounting: &J::Value, peer: bool) -> JsResult<J> {
    let result = js.record_static(&[("conversationId", js.get_static(session, "conversationId")?)])?;
    if !js.is_undefined(accounting) {
        js.define(&result, "runId", &js.get_static(accounting, "runId")?)?;
    }
    if peer {
        js.define(
            &result,
            "agentId",
            &js.get_static(&js.get_static(session, "definition")?, "id")?,
        )?;
        let kind = js.opt_get_static(
            &js.get_static(&js.get_static(session, "options")?, "team")?,
            "agentType",
        )?;
        js.define(
            &result,
            "agentType",
            &if js.nullish(&kind) { js.string("worker") } else { kind },
        )?;
    }
    Ok(result)
}

fn inspect_available<J: Js>(js: J, scope: &J::Value, session: &J::Value) -> JsResult<J> {
    if js.is_undefined(scope) || js.is_undefined(session) {
        return Ok(js.boolean(false));
    }
    let registry = js.get_static(scope, "registry")?;
    let rows = js.call_static(&registry, "registrations", &[js.string("UserPromptSubmit")])?;
    Ok(js.boolean(!js.equal(&js.get_static(&rows, "length")?, &js.number(0.0))))
}
