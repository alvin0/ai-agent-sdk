use super::{
    Js, JsResult,
    callback::{CallbackScope, bind_callback},
    iterable,
    promise::{Scope, promise},
    session::freeze,
    sync_policy::overlay,
};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let host = js.get(args, "1")?;
    let second = js.get(args, "2")?;
    let hooks = js.get(args, "3")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("lookup") => lookup(js, &host, second),
        Some("retainedSnapshot") => {
            let key = if js.truthy(&js.get_static(&host, "sharedMemory")?) {
                "memory"
            } else {
                "closedMemory"
            };
            let store = js.get_static(&host, key)?;
            let snapshot = overlay(js, second)?;
            if !js.nullish(&store) {
                let memory = js.call_static(&store, "snapshot", &[])?;
                if !js.nullish(&memory) {
                    js.set_static(&snapshot, "memory", &memory)?;
                }
            }
            freeze(js, snapshot)
        }
        Some("activationSnapshot") => activations(js, &host),
        _ => combined(js, host, second, hooks),
    }
}

fn lookup<J: Js>(js: J, host: &J::Value, signal: J::Value) -> JsResult<J> {
    let options = js.object()?;
    let cwd = js.get_static(&js.get_static(host, "options")?, "skillCwd")?;
    if !js.is_undefined(&cwd) {
        js.set_static(
            &options,
            "cwd",
            &js.get_static(&js.get_static(host, "options")?, "skillCwd")?,
        )?;
    }
    if !js.is_undefined(&signal) {
        js.set_static(&options, "signal", &signal)?;
    }
    Ok(options)
}

pub(super) fn legacy_skill<J: Js>(js: J, source: &J::Value) -> JsResult<J> {
    let output = js.record(&[
        ("id", js.get_static(source, "id")?),
        ("provider", js.get_static(source, "provider")?),
        ("source", js.get_static(source, "source")?),
    ])?;
    if !js.is_undefined(&js.get_static(source, "resourceBase")?) {
        let resource = freeze(js, overlay(js, js.get_static(source, "resourceBase")?)?)?;
        js.set_static(&output, "resourceBase", &resource)?;
    }
    freeze(js, output)
}

fn activations<J: Js>(js: J, host: &J::Value) -> JsResult<J> {
    let activated = js.new_instance("Map", &[])?;
    let pending = js.get_static(host, "pendingSkillActivations")?;
    let pending = if js.nullish(&pending) { js.array(&[])? } else { pending };
    iterable::for_each(js, &pending, |entry| {
        js.call_static(&activated, "set", &[js.get_static(&entry, "id")?, entry])?;
        Ok(())
    })?;
    for method in ["activatedSkillReferences", "activatedSummaries"] {
        let catalog = js.get_static(host, "skillCatalog")?;
        if js.nullish(&catalog) {
            continue;
        }
        let source = js.call_static(&catalog, method, &[])?;
        if js.nullish(&source) {
            continue;
        }
        iterable::for_each(js, &source, |entry| {
            insert_activation(js, &activated, entry, method == "activatedSummaries")
        })?;
    }
    let values = iterable::collect(js, &js.call_static(&activated, "values", &[])?)?;
    let compare = js.function(move |[left, right, _]| {
        js.call_static(
            &js.get_static(&left, "id")?,
            "localeCompare",
            &[js.get_static(&right, "id")?],
        )
    })?;
    freeze(js, js.call_static(&values, "sort", &[compare])?)
}

fn insert_activation<J: Js>(js: J, map: &J::Value, entry: J::Value, legacy: bool) -> JsResult<J, ()> {
    let id = js.get_static(&entry, "id")?;
    if legacy && js.truthy(&js.call_static(map, "has", std::slice::from_ref(&id))?) {
        return Ok(());
    }
    let (id, entry) = if legacy {
        (js.get_static(&entry, "id")?, legacy_skill(js, &entry)?)
    } else {
        (id, entry)
    };
    js.call_static(map, "set", &[id, entry])?;
    Ok(())
}

fn combined<J: Js>(js: J, host: J::Value, accounting: J::Value, hooks: J::Value) -> JsResult<J> {
    let user = js.get_static(&js.get_static(&host, "options")?, "hooks")?;
    let result = overlay(js, user.clone())?;
    let lifecycle = js.get_static(&host, "lifecycle")?;
    let uses_scope = !js.is_undefined(&js.get_static(&lifecycle, "scope")?);
    let data = js.record(&[
        ("user", user),
        ("host", host),
        ("accounting", accounting),
        ("hooks", hooks),
    ])?;
    for (method, operation) in [
        ("afterToolBatch", "sessionHookAfterBatch"),
        ("beforeStep", "sessionHookStep"),
        ("onRequestError", "sessionHookRequestError"),
    ] {
        if method == "afterToolBatch" && !uses_scope {
            continue;
        }
        let callback = bind_callback(js, &data, move |[data, input, signal]| {
            let task = Hook {
                js,
                data,
                input,
                signal,
                state: js.object()?,
            };
            promise(js, |scope| async move { task.run(&scope, operation).await })
        })?;
        js.set_static(&result, method, &callback)?;
    }
    Ok(result)
}

#[derive(Clone)]
struct Hook<J: Js> {
    js: J,
    data: J::Value,
    input: J::Value,
    signal: J::Value,
    state: J::Value,
}

impl<J: Js> Hook<J> {
    fn data(&self, name: &'static str) -> JsResult<J> {
        self.js.get_static(&self.data, name)
    }

    fn host(&self, name: &'static str) -> JsResult<J> {
        self.js.get_static(&self.data("host")?, name)
    }

    fn hook(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get_static(&self.data("hooks")?, name)?, &js.undefined(), args)
    }

    async fn run(&self, scope: &Scope<J>, operation: &str) -> JsResult<J> {
        let js = self.js;
        let methods: &[&str] = match operation {
            "sessionHookAfterBatch" => &["batchUser", "skills"],
            "sessionHookRequestError" => &["recovery", "stopped", "errorUser"],
            _ => {
                js.set_static(&self.state, "generation", &self.generation()?)?;
                js.set_static(&self.state, "entries", &self.entry_count()?)?;
                &[
                    "drain",
                    "compactor",
                    "stopped",
                    "proceed",
                    "memory",
                    "stepUser",
                    "prepend",
                ]
            }
        };
        let callbacks = js.object()?;
        let mut lifetime = CallbackScope::new(js);
        for &name in methods {
            let effect = self.clone();
            let callback = lifetime.function(move |_| effect.effect(name))?;
            let key = match name {
                "batchUser" | "errorUser" | "stepUser" => "user",
                _ => name,
            };
            js.set_static(&callbacks, key, &callback)?;
        }
        let pending = self.hook(
            "agentDefinitionTask",
            &[
                js.string(operation),
                js.object()?,
                callbacks,
                js.record(&[("opaqueErrors", js.boolean(true))])?,
            ],
        );
        let result = scope.wait_result(pending).await?;
        if operation == "sessionHookStep" {
            js.get_static(&self.state, "decision")
        } else {
            Ok(result)
        }
    }

    fn generation(&self) -> JsResult<J> {
        self.js.call_static(&self.host("currentHistory")?, "generation", &[])
    }

    fn entry_count(&self) -> JsResult<J> {
        let js = self.js;
        js.get_static(
            &js.call_static(&self.host("currentHistory")?, "entries", &[])?,
            "length",
        )
    }

    fn projection(&self) -> JsResult<J> {
        let js = self.js;
        if js.equal(&self.generation()?, &js.get_static(&self.state, "generation")?)
            && js.equal(&self.entry_count()?, &js.get_static(&self.state, "entries")?)
        {
            return Ok(self.input.clone());
        }
        let next = overlay(js, self.input.clone())?;
        let messages = self.hook(
            "normalizeToolPairing",
            &[js.call_static(&self.host("currentHistory")?, "messages", &[])?],
        )?;
        js.set_static(&next, "messages", &messages)?;
        js.set_static(
            &next,
            "snapshot",
            &js.call_static(&self.host("currentHistory")?, "snapshot", &[])?,
        )?;
        Ok(next)
    }

    fn compactor(&self, method: &str, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let compactor = self.host("compactor")?;
        if !js.is_undefined(&compactor) {
            self.hook(
                "bindCompactionAccounting",
                &[self.host("compactor")?, self.data("accounting")?],
            )?;
        }
        let current = self.host("compactor")?;
        if js.nullish(&current) {
            Ok(js.undefined())
        } else {
            js.call(&current, method, &[input])
        }
    }

    fn effect(&self, name: &str) -> JsResult<J> {
        let js = self.js;
        match name {
            "batchUser" => js.opt_call(
                &self.data("user")?,
                "afterToolBatch",
                &[self.input.clone(), self.signal.clone()],
            ),
            "skills" => js.call_static(&self.host("lifecycle")?, "skills", &[]),
            "recovery" => self.compactor("onRequestError", self.input.clone()),
            "stopped" => Ok(js.boolean(!js.is_undefined(&js.opt_get_static(&self.data("accounting")?, "usageStop")?))),
            "drain" => js.call_static(&self.data("host")?, "drainInjections", &[]),
            "compactor" => self.compactor("beforeStep", self.projection()?),
            "proceed" => {
                self.set_decision(self.proceed()?)?;
                Ok(js.undefined())
            }
            "memory" => self.memory(),
            "prepend" => self.prepend(),
            _ => {
                let hook = self.clone();
                let is_step = name == "stepUser";
                promise(js, |scope| async move { hook.user(&scope, is_step).await })
            }
        }
    }

    fn memory(&self) -> JsResult<J> {
        let js = self.js;
        js.set_static(&self.state, "refreshed", &self.projection()?)?;
        let memory = self.hook(
            "renderRuntimeMemory",
            &[
                self.host("currentMemory")?,
                js.get_static(&js.get_static(&self.host("definition")?, "memory")?, "maxInjectedChars")?,
                self.data("accounting")?,
            ],
        )?;
        js.set_static(&self.state, "memory", &memory)?;
        Ok(js.undefined())
    }

    fn proceed(&self) -> JsResult<J> {
        self.js.record(&[("kind", self.js.string("proceed"))])
    }

    fn set_decision(&self, decision: J::Value) -> JsResult<J, ()> {
        self.js.set_static(&self.state, "decision", &decision)
    }

    async fn user(&self, scope: &Scope<J>, step: bool) -> JsResult<J> {
        let js = self.js;
        let user = self.data("user")?;
        if !step {
            let reply = scope
                .wait_result(js.opt_call(&user, "onRequestError", std::slice::from_ref(&self.input)))
                .await?;
            return Ok(if js.nullish(&reply) { js.string("fail") } else { reply });
        }
        let function = js.opt_get_static(&user, "beforeStep")?;
        let pending = if js.nullish(&function) {
            Ok(js.undefined())
        } else {
            js.invoke(&function, &user, &[self.with_memory()?])
        };
        let reply = scope.wait_result(pending).await?;
        let reply = if js.nullish(&reply) { self.proceed()? } else { reply };
        self.set_decision(reply.clone())?;
        js.get_static(&reply, "kind")
    }

    fn with_memory(&self) -> JsResult<J> {
        let js = self.js;
        let refreshed = js.get_static(&self.state, "refreshed")?;
        let memory = js.get_static(&self.state, "memory")?;
        if empty(js, &memory)? {
            return Ok(refreshed);
        }
        let context = overlay(js, refreshed.clone())?;
        let messages = joined(js, &memory, &js.get_static(&refreshed, "messages")?)?;
        js.set_static(&context, "messages", &freeze(js, messages)?)?;
        Ok(context)
    }

    fn prepend(&self) -> JsResult<J> {
        let js = self.js;
        let messages = js.get_static(&js.get_static(&self.state, "refreshed")?, "messages")?;
        let decision = js.get_static(&self.state, "decision")?;
        let memory = if js.is_undefined(&js.get_static(&decision, "messages")?) {
            js.get_static(&self.state, "memory")?
        } else {
            js.array(&[])?
        };
        let prepend = js.get_static(&decision, "prepend")?;
        let prepend = if js.nullish(&prepend) {
            iterable::collect(js, &memory)?
        } else {
            joined(js, &memory, &prepend)?
        };
        let decision = if empty(js, &prepend)? {
            decision
        } else {
            let result = overlay(js, decision)?;
            js.set_static(&result, "prepend", &prepend)?;
            result
        };
        self.set_decision(self.hook("bindStepProjectionSources", &[decision, messages])?)?;
        Ok(js.undefined())
    }
}

fn empty<J: Js>(js: J, values: &J::Value) -> JsResult<J, bool> {
    Ok(js.equal(&js.get_static(values, "length")?, &js.number(0.0)))
}

fn joined<J: Js>(js: J, first: &J::Value, second: &J::Value) -> JsResult<J> {
    let first = iterable::collect(js, first)?;
    let second = iterable::collect(js, second)?;
    js.call_static(&first, "concat", &[second])
}
