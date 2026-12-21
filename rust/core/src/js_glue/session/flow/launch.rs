use super::{Flow, Js, JsResult};

impl<J: Js> Flow<J> {
    fn failure(&self, owner: &J::Value, entry: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        if js.is_undefined(entry) {
            return Ok(Some(self.session_error(owner)?));
        }
        let denial = js.get(entry, "denial")?;
        Ok(js.truthy(&denial).then_some(denial))
    }
    pub(super) fn later(&self, callback: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(
            &js.call(&js.global_value("Promise")?, "resolve", &[])?,
            "then",
            &[callback],
        )
    }
    pub(super) fn scope(&self, entry: &J::Value, controller: &J::Value) -> JsResult<J> {
        let js = self.js;
        let signal = js.get(&js.get(entry, "invocation")?, "signal")?;
        let scope = self.h("runAbortScope", &[controller.clone(), signal])?;
        js.set(entry, "scope", &scope)?;
        Ok(scope)
    }
    pub(super) fn compact(
        &self,
        owner: J::Value,
        invocation: J::Value,
        (config, public): (J::Value, bool),
    ) -> JsResult<J> {
        let js = self.js;
        let call = if public && js.is_undefined(&invocation) {
            js.object()?
        } else {
            invocation
        };
        let entry = self.enter(
            &owner,
            call,
            super::Operation {
                op: "compact",
                config: &js.undefined(),
                instructions: &js.undefined(),
            },
        )?;
        let done = if let Some(error) = self.failure(&owner, &entry)? {
            js.call(&js.global_value("Promise")?, "reject", &[error])?
        } else {
            js.set(&entry, "owner", &owner)?;
            js.set(&entry, "configuration", &config)?;
            let state = js.get(&entry, "state")?;
            let controller = js.new_instance("AbortController", &[])?;
            self.scope(&entry, &controller)?;
            js.set(&entry, "schemas", &self.project(&js.get(&state, "tools")?)?)?;
            let pending = self.later(self.bind(&entry, Self::compact_start)?)?;
            let done = js.call(
                &pending,
                "finally",
                &[self.bind(&entry, |f, d, _| {
                    f.h("expireReleaseActive", &[f.js.get(d, "state")?])?;
                    f.js.call(&f.js.get(d, "scope")?, "dispose", &[])
                })?],
            )?;
            js.set(
                &state,
                "active",
                &js.record(&[("controller", controller), ("done", done.clone())])?,
            )?;
            done
        };
        if !public {
            return Ok(done);
        }
        js.call(
            &done,
            "then",
            &[js.entry("compactResult", |js, [result, _, _]| {
                if !js.is_undefined(&js.get(&result, "failure")?) {
                    return Err(js.throw(js.get(&result, "failure")?));
                }
                js.get(&result, "result")
            })?],
        )
    }
    pub(super) fn discover(&self, d: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        self.h(
            "discoverRunSkills",
            &[
                js.get(d, "owner")?,
                js.get(&js.get(d, "scope")?, "signal")?,
                js.get(&js.get(d, "state")?, "pendingSkills")?,
            ],
        )
    }
    pub(super) fn discovered(&self, state: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(
            &js.global_value("Reflect")?,
            "deleteProperty",
            &[state.clone(), js.string("pendingSkills")],
        )
    }
    fn compact_start(&self, d: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        if self.flag(&js.get(&js.get(d, "grant")?, "run")?, "discovery")? {
            self.h(
                "follow",
                &[
                    self.bind(d, Self::discover)?,
                    self.bind(d, |f, d, args| {
                        f.discovered(&f.js.get(d, "state")?)?;
                        f.compact_ready(d, args)
                    })?,
                ],
            )
        } else {
            self.h("adopt", &[self.bind(d, Self::compact_ready)?])
        }
    }
    fn compact_ready(&self, d: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let owner = js.get(d, "owner")?;
        let state = js.get(d, "state")?;
        let engine = js.get(&state, "engine")?;
        let policy = self.compaction(&owner)?;
        let options = js.record(&[
            ("lifecycle", js.get(&state, "lifecycle")?),
            ("signal", js.get(&js.get(d, "scope")?, "signal")?),
        ])?;
        let config = js.get(d, "configuration")?;
        if !js.is_undefined(&config) {
            js.set(&options, "configuration", &config)?;
        }
        self.h(
            "performRuntimeCompaction",
            &[
                owner,
                engine,
                js.get(d, "invocation")?,
                policy,
                js.get(d, "schemas")?,
                options,
            ],
        )
    }
    pub(super) fn launch(&self, owner: J::Value, input: J::Value, launch: super::Launch<J::Value>) -> JsResult<J> {
        let super::Launch {
            invocation,
            run,
            instructions,
            config,
        } = launch;
        let js = self.js;
        let call = if !run && js.is_undefined(&invocation) {
            js.object()?
        } else {
            invocation
        };
        let entry = self.enter(
            &owner,
            call,
            super::Operation {
                op: if run { "run" } else { "stream" },
                config: &config,
                instructions: &instructions,
            },
        )?;
        if let Some(error) = self.failure(&owner, &entry)? {
            return if run {
                js.call(&js.global_value("Promise")?, "reject", &[error])
            } else {
                Err(js.throw(error))
            };
        }
        js.set(&entry, "owner", &owner)?;
        js.set(&entry, "input", &input)?;
        js.set(&entry, "configuration", &config)?;
        js.set(&entry, "instructions", &instructions)?;
        if !run {
            return self.stream(&entry);
        }
        let plan = js.get(&js.get(&entry, "grant")?, "run")?;
        if self.is(&js.get(&plan, "launch")?, "key", "observe")? {
            return self.h(
                "consumeWithObserver",
                &[
                    self.stream(&entry)?,
                    js.get(&js.get(&entry, "invocation")?, "onEvent")?,
                    self.field(&owner, "observerTimeout")?,
                ],
            );
        }
        let controller = js.new_instance("AbortController", &[])?;
        self.scope(&entry, &controller)?;
        let running = self.later(self.bind(&entry, Self::deferred_drive)?)?;
        self.track(&entry, controller, running)
    }
    pub(super) fn track(&self, d: &J::Value, controller: J::Value, running: J::Value) -> JsResult<J> {
        let js = self.js;
        let scope = js.get(d, "scope")?;
        let done = if js.is_undefined(&js.get(&js.get(d, "invocation")?, "signal")?) {
            running
        } else {
            js.call(&running, "finally", &[js.get(&scope, "dispose")?])?
        };
        js.set(
            &js.get(d, "state")?,
            "active",
            &js.record(&[("controller", controller), ("done", done.clone())])?,
        )?;
        let owner = js.get(d, "owner")?;
        let signal = js.get(&scope, "signal")?;
        let name = self.field(&owner, "notification")?;
        if !js.equal(&name, &js.null()) {
            // The optional notification has always been best effort.
            if let Err(error) = self.notify(&owner, name, signal) {
                js.caught(error)?;
            }
        }
        Ok(done)
    }
    fn notify(&self, owner: &J::Value, name: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let inputs = self.h("sessionInputs", &[js.get(owner, "options")?])?;
        let team = js.get(&inputs, "team")?;
        if js.nullish(&team) {
            return Ok(js.undefined());
        }
        let port = js.get(&team, "team")?;
        let callback = js.get(&port, "observeInvocation")?;
        if js.nullish(&callback) {
            return Ok(js.undefined());
        }
        js.invoke(&callback, &port, &[name, signal])
    }
}
