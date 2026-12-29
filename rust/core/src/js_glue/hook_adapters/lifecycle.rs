mod end;
mod session;

use super::{Hooks, Js, JsResult, decision, overlay};
use crate::js_glue::{Type, callback::callback_with, promise::promise};

pub(in crate::js_glue) fn factory<J: Js>(js: J, api: J::Value) -> JsResult<J> {
    let api = overlay(
        js,
        api,
        &[
            ("owners", js.new_instance("WeakMap", &[])?),
            ("models", js.new_instance("WeakMap", &[])?),
        ],
    )?;
    callback_with(js, &api, dispatch)
}

fn dispatch<J: Js>(js: J, api: J::Value, args: &[J::Value]) -> JsResult<J> {
    let get = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
    let name = js.text(&get(0)).unwrap_or_default();
    let hooks = Hooks { js, api, scope: get(2) };
    if name == "session" {
        return session::create(hooks, get(1), get(2), get(3));
    }
    other(hooks, &name, get)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn other<J: Js>(hooks: Hooks<J>, name: &str, get: impl Fn(usize) -> J::Value) -> JsResult<J> {
    let js = hooks.js;
    match name {
        "sessionLifecycle" => hooks.map("owners", "get", &[get(1)]),
        "tracker" => Tracker::create(js),
        "options" => options(hooks, get(1), get(2)),
        "beginStandalone" => standalone(hooks, get(1)),
        "endStandalone" => {
            let hooks = Hooks { scope: get(1), ..hooks };
            let reason = if js.truthy(&get(2)) { "error" } else { "close" };
            promise(js, |job| async move {
                job.wait_result(hooks.fire(
                    "SessionEnd",
                    js.record_static(&[("reason", js.string(reason))])?,
                    (signal(js)?, js.undefined()),
                ))
                .await?;
                Ok(js.undefined())
            })
        }
        _ => Err(js.error("TypeError", "Unknown hook lifecycle method")),
    }
}

fn options<J: Js>(hooks: Hooks<J>, common: J::Value, local: J::Value) -> JsResult<J> {
    let js = hooks.js;
    let result = js.object()?;
    let output = result.clone();
    let input = js.record_static(&[("common", js.boolean(!js.is_undefined(&common)))])?;
    hooks.policy("hookLifecycleOptions", input, move |step, _| {
        if js.equal(&step, &js.string("merge")) {
            let mut rows = sources(js, &common)?;
            rows.extend(sources(js, &local)?);
            js.set_static(&output, "lifecycleHooks", &js.array(&rows)?)?;
        } else if !js.is_undefined(&local) {
            js.set_static(&output, "lifecycleHooks", &local)?;
        }
        Ok(js.undefined())
    })?;
    Ok(result)
}

fn sources<J: Js>(js: J, value: &J::Value) -> JsResult<J, Vec<J::Value>> {
    if js.is_undefined(value) {
        Ok(Vec::new())
    } else if js.is_array(value)? {
        let copied = js.call_static(&js.global_value("Array")?, "from", std::slice::from_ref(value))?;
        js.elements(&copied)
    } else {
        Ok(vec![value.clone()])
    }
}

fn standalone<J: Js>(hooks: Hooks<J>, input: J::Value) -> JsResult<J> {
    let js = hooks.js;
    let effects = hooks.effects(
        input,
        &[
            "start",
            "hasSystem",
            "systemLoaded",
            "assertRunning",
            "switch",
            "inspect",
        ],
        |hooks, input, name, _| match name {
            "start" => hooks.emit("SessionStart", js_string_record(hooks.js, "source", "startup")?),
            "hasSystem" => Ok(hooks
                .js
                .boolean(hooks.js.truthy(&hooks.js.get_static(&input, "system")?))),
            "systemLoaded" => hooks.instructions(hooks.js.string("agent-system"), "session-start"),
            "assertRunning" => hooks.assert_running(),
            "switch" => hooks.model_switch(
                hooks.js.get_static(&input, "history")?,
                hooks.js.get_static(&input, "config")?,
                hooks.js.undefined(),
            ),
            _ => hooks.api(
                "inspectPendingPrompts",
                &[hooks.scope.clone(), hooks.js.get_static(&input, "history")?],
            ),
        },
    )?;
    hooks.task("hookLifecycleStandalone", js.object()?, effects)
}

impl<J: Js> Hooks<J> {
    fn model_switch(&self, owner: J::Value, next: J::Value, initial: J::Value) -> JsResult<J> {
        let js = self.js;
        let next = model(js, &next)?;
        let mut previous = self.map("models", "get", std::slice::from_ref(&owner))?;
        if js.nullish(&previous) {
            previous = initial;
        }
        let previous = if js.is_undefined(&previous) {
            js.null()
        } else {
            model(js, &previous)?
        };
        let input = js.record_static(&[("previous", previous), ("next", next.clone())])?;
        let effects = self.effects(
            (owner, next),
            &["pre", "assertRunning", "commit", "post", "deny"],
            |hooks, (owner, next), name, value| match name {
                "pre" => hooks.fire_decision("PreModelSwitch", value, hooks.js.undefined()),
                "assertRunning" => hooks.assert_running(),
                "commit" => {
                    hooks.map("models", "set", &[owner, next])?;
                    Ok(hooks.js.undefined())
                }
                "post" => hooks.emit("PostModelSwitch", value),
                _ => error_code(hooks.js, "LIFECYCLE_MODEL_SWITCH_DENIED", value),
            },
        )?;
        self.task("hookLifecycleSwitch", input, effects)
    }

    fn emit(&self, event: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let fired = self.fire(event, value, (js.undefined(), js.undefined()))?;
        js.call_static(&fired, "then", &[js.function(move |_| Ok(js.undefined()))?])
    }

    fn fire_decision(&self, event: &str, value: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let fired = self.fire(event, value, (signal, js.undefined()))?;
        js.call_static(
            &fired,
            "then",
            &[js.function(move |[value, _, _]| decision(js, &value))?],
        )
    }

    fn instructions(&self, source: J::Value, reason: &str) -> JsResult<J> {
        let js = self.js;
        self.emit(
            "InstructionsLoaded",
            js.record_static(&[("source", source), ("loadReason", js.string(reason))])?,
        )
    }
}

fn model<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    js.record_static(&[
        ("provider", js.get_static(value, "provider")?),
        ("model", js.get_static(value, "model")?),
    ])
}

fn signal<J: Js>(js: J) -> JsResult<J> {
    js.get_static(&js.new_instance("AbortController", &[])?, "signal")
}

fn error_code<J: Js>(js: J, code: &str, reason: J::Value) -> JsResult<J> {
    let error = js.new_instance("Error", &[reason])?;
    js.set_static(&error, "code", &js.string(code))?;
    Err(js.throw(error))
}

fn js_string_record<J: Js>(js: J, key: &str, text: &str) -> JsResult<J> {
    js.record(&[(key, js.string(text))])
}

struct Tracker<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Tracker<J> {
    fn create(js: J) -> JsResult<J> {
        let sessions = js.new_instance("Set", &[])?;
        let registry = js.global_value("FinalizationRegistry")?;
        let finalizers = if js.type_of(&registry) == Type::Function {
            let remove = crate::js_glue::callback::bind_callback(js, &sessions, move |[sessions, item, _]| {
                js.call_static(&sessions, "delete", &[item])
            })?;
            js.construct(&registry, &[remove])?
        } else {
            js.undefined()
        };
        let state = js.record_static(&[
            ("sessions", sessions),
            ("finalizers", finalizers),
            ("sweepAt", js.number(64.0)),
        ])?;
        let facade = js.object()?;
        for name in ["size", "add", "delete", "close"] {
            let method = callback_with(js, &state, move |js, state, args| {
                Tracker { js, state }.call(name, args)
            })?;
            js.set(&facade, name, &method)?;
        }
        Ok(facade)
    }

    fn call(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let sessions = js.get_static(&self.state, "sessions")?;
        let finalizers = js.get_static(&self.state, "finalizers")?;
        match (name, args) {
            ("size", _) => js.get_static(&sessions, "size"),
            ("add", [session, item]) => self.add((&sessions, &finalizers), session, item),
            ("delete", [item]) => self.delete(&sessions, &finalizers, item),
            ("close", _) => self.close(&sessions, &finalizers),
            _ => Err(js.error("TypeError", "Unknown hook tracker method")),
        }
    }

    fn add(&self, (sessions, finalizers): (&J::Value, &J::Value), session: &J::Value, item: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.call_static(sessions, "add", std::slice::from_ref(item))?;
        if !js.is_undefined(finalizers) {
            js.call_static(finalizers, "register", &[session.clone(), item.clone(), item.clone()])?;
        } else if self.size(sessions)? >= js.numeric(&js.get_static(&self.state, "sweepAt")?).unwrap_or_default() {
            self.sweep(sessions)?;
        }
        Ok(js.undefined())
    }

    fn sweep(&self, sessions: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        for item in self.items(sessions)? {
            if js.is_undefined(&js.call_static(&item, "deref", &[])?) {
                js.call_static(sessions, "delete", &[item])?;
            }
        }
        js.set_static(
            &self.state,
            "sweepAt",
            &js.number((self.size(sessions)? * 2.0).max(64.0)),
        )
    }

    fn items(&self, sessions: &J::Value) -> JsResult<J, Vec<J::Value>> {
        self.js.elements(&self.js.call_static(
            &self.js.global_value("Array")?,
            "from",
            std::slice::from_ref(sessions),
        )?)
    }

    fn size(&self, sessions: &J::Value) -> JsResult<J, f64> {
        Ok(self
            .js
            .numeric(&self.js.get_static(sessions, "size")?)
            .unwrap_or_default())
    }

    fn delete(&self, sessions: &J::Value, finalizers: &J::Value, item: &J::Value) -> JsResult<J> {
        self.js.call_static(sessions, "delete", std::slice::from_ref(item))?;
        self.js.opt_call(finalizers, "unregister", std::slice::from_ref(item))?;
        Ok(self.js.undefined())
    }

    fn close(&self, sessions: &J::Value, finalizers: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut closing = Vec::new();
        for item in self.items(sessions)? {
            self.delete(sessions, finalizers, &item)?;
            let session = js.call_static(&item, "deref", &[])?;
            if !js.is_undefined(&session) {
                // The session owns the active lifecycle, including Rust run
                // handles whose callbacks never enter the hook adapter.
                closing.push(js.call_static(&session, "close", &[])?);
            }
        }
        js.call_static(&js.global_value("Promise")?, "allSettled", &[js.array(&closing)?])
    }
}
