mod consumer;
mod lifecycle;
mod run;

use super::{Js, JsResult};
use crate::js_glue::{
    Type,
    callback::bind_callback,
    session::{accessor, freeze, property},
};
use std::{cell::RefCell, rc::Rc};

struct Session<J: Js> {
    js: J,
    host: J::Value,
    hooks: J::Value,
    native_provider: J::Value,
    observer_timeout: f64,
    owner_signal: J::Value,
    active: RefCell<Option<J::Value>>,
    closing: RefCell<Option<J::Value>>,
}

pub(in crate::js_glue) fn create<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let host = js.get(args, "0")?;
    let definition = js.get(args, "1")?;
    let options = default_record(js, js.get(args, "2")?)?;
    let context = default_record(js, js.get(args, "3")?)?;
    let config = invoke(
        js,
        &hooks,
        "createConfiguredSession",
        &[host.clone(), definition.clone(), options, context.clone()],
    )?;
    let state = Rc::new(Session {
        js,
        hooks,
        host,
        observer_timeout: js.numeric(&js.get(&config, "observerTimeoutMs")?).unwrap_or(30_000.0),
        native_provider: js.get(&js.get(&definition, "model")?, "provider")?,
        owner_signal: js.get(&context, "ownerSignal")?,
        active: RefCell::default(),
        closing: RefCell::default(),
    });
    let definition_id = js.get(&js.get(&definition, "legacy")?, "id")?;
    state.view(&js.get(&config, "session")?, definition_id)
}

fn default_record<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.is_undefined(&value) {
        js.object()
    } else {
        Ok(value)
    }
}

fn invoke<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

impl<J: Js> Session<J> {
    fn view(self: &Rc<Self>, legacy: &J::Value, definition_id: J::Value) -> JsResult<J> {
        let js = self.js;
        let prototype = js.object()?;
        self.accessors(&prototype, legacy)?;
        let names = [
            "run",
            "stream",
            "inject",
            "hasUnansweredInput",
            "imageRetentionStats",
            "runPending",
            "snapshot",
            "compact",
            "reset",
            "close",
            "whenIdle",
            "closeForTeam",
        ];
        self.bind_methods((&prototype, legacy), &names, false)?;
        let view = js.call(&js.global_value("Object")?, "create", &[prototype])?;
        js.set_static(&view, "teamPort", &self.team_port(legacy, definition_id)?)?;
        Ok(view)
    }

    fn accessors(self: &Rc<Self>, target: &J::Value, legacy: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let conversation = bind_callback(js, legacy, move |[session, _, _]| js.get(&session, "conversationId"))?;
        property(js, target, "conversationId", ("get", conversation))?;
        let state = Rc::clone(self);
        accessor(js, target, "isRunning", move |_| {
            Ok(js.boolean(state.active.borrow().is_some()))
        })
    }

    fn team_port(self: &Rc<Self>, legacy: &J::Value, id: J::Value) -> JsResult<J> {
        let js = self.js;
        let team = js.record_static(&[("definition", freeze(js, js.record_static(&[("id", id)])?)?)])?;
        self.accessors(&team, legacy)?;
        let names = ["inject", "whenIdle", "hasUnansweredInput", "lastOutcome", "runPending"];
        self.bind_methods((&team, legacy), &names, true)?;
        freeze(js, team)
    }

    fn bind_methods(
        self: &Rc<Self>,
        (target, legacy): (&J::Value, &J::Value),
        names: &[&str],
        team: bool,
    ) -> JsResult<J, ()> {
        let js = self.js;
        let state = Rc::clone(self);
        let dispatch = js.function5(move |[session, name, first, second, _]| {
            let name = js.text(&name).unwrap_or_default();
            if team {
                state.team_method(session, &name, first)
            } else {
                state.dispatch(&name, session, [first, second])
            }
        })?;
        let names = names.iter().map(|name| js.string(name)).collect::<Vec<_>>();
        self.hook(
            "bindSessionMethods",
            &[
                target.clone(),
                dispatch,
                legacy.clone(),
                js.array(&names)?,
                js.boolean(team),
            ],
        )?;
        Ok(())
    }

    fn team_method(self: &Rc<Self>, session: J::Value, name: &str, input: J::Value) -> JsResult<J> {
        match name {
            "inject" => self.inject(&session, input, true),
            "whenIdle" => self.when_idle(input),
            "runPending" => self.run_pending_team(session, input),
            _ => self.js.call(&session, name, &[]),
        }
    }

    fn dispatch(self: &Rc<Self>, name: &str, session: J::Value, [first, second]: [J::Value; 2]) -> JsResult<J> {
        match name {
            "run" => self.run(session, first, second),
            "stream" => self.stream(session, first, second),
            "runPending" => self.run_pending(session, first),
            "inject" => self.inject(&session, first, false),
            "whenIdle" => self.when_idle(first),
            "compact" => self.compact(session, first),
            "reset" => self.reset(&session),
            "close" => self.close(&session),
            "closeForTeam" => self.close_team(session),
            _ => self.js.call(&session, name, &[]),
        }
    }

    fn capture(&self, options: J::Value) -> JsResult<J> {
        self.hook(
            "captureInvocationOptions",
            &[options, self.js.get(&self.host, "selection")?],
        )
    }

    fn assert_open(&self) -> JsResult<J, ()> {
        self.admit("open", serde_json::json!({"closing": self.closing.borrow().is_some()}))
    }

    fn assert_owner_active(&self) -> JsResult<J, ()> {
        self.admit(
            "owner",
            serde_json::json!({"aborted": self.aborted(&self.owner_signal)?}),
        )
    }

    fn admit(&self, operation: &str, facts: serde_json::Value) -> JsResult<J, ()> {
        let mut facts = facts;
        if let Some(facts) = facts.as_object_mut() {
            facts.insert("operation".into(), serde_json::json!(operation));
        }
        match crate::composition::admit_runtime_session(&facts) {
            Ok(_) => Ok(()),
            Err(fault) if fault.name == "Error" => Err(self.js.error("Error", &fault.message)),
            Err(fault) => Err(self.fault(&fault.message, fault.name, &self.js.undefined())?),
        }
    }

    fn fault(&self, message: &str, code: &str, cause: &J::Value) -> JsResult<J, J::Error> {
        let js = self.js;
        let options = if js.is_undefined(cause) {
            js.undefined()
        } else {
            js.record_static(&[("cause", cause.clone())])?
        };
        let error = js.construct(
            &js.get_object_static(&self.hooks, "AgentSdkError")?,
            &[js.string(message), js.string(code), options],
        )?;
        Ok(js.throw(error))
    }

    fn aborted(&self, signal: &J::Value) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.opt_get(signal, "aborted")?))
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        invoke(self.js, &self.hooks, name, args)
    }

    fn operations(&self) -> JsResult<J> {
        self.js.get(&self.host, "operations")
    }

    fn begin(&self) -> JsResult<J> {
        let js = self.js;
        self.assert_open()?;
        self.assert_owner_active()?;
        self.admit("start", serde_json::json!({"active": self.active.borrow().is_some()}))?;
        let waiters = js.new_instance("Set", &[])?;
        self.active.replace(Some(waiters.clone()));
        Ok(waiters)
    }

    fn finish(&self, operation: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if self
            .active
            .borrow()
            .as_ref()
            .is_some_and(|active| js.equal(active, operation))
        {
            self.active.take();
            let callback = js.function(move |[finish, _, _]| js.invoke(&finish, &js.undefined(), &[]))?;
            js.call(operation, "forEach", &[callback])?;
        }
        Ok(())
    }

    fn operation_options(&self, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let signal = js.get(options, "signal")?;
        let signal = if js.is_undefined(&self.owner_signal) {
            signal
        } else if js.is_undefined(&signal) {
            self.owner_signal.clone()
        } else {
            js.combine_abort_signals(&[signal, self.owner_signal.clone()])?
        };
        if js.is_undefined(&signal) {
            js.object()
        } else {
            js.record_static(&[("signal", signal)])
        }
    }
}

fn model_overlay<J: Js>(js: J, target: &J::Value, options: &J::Value) -> JsResult<J, ()> {
    let model = js.get(options, "model")?;
    if !js.is_undefined(&model) {
        let overlay = js.record_static(&[
            ("provider", js.get(&model, "provider")?),
            ("model", js.get(&model, "id")?),
        ])?;
        js.set_static(target, "model", &overlay)?;
    }
    let tokens = js.get(options, "maxTokens")?;
    if !js.is_undefined(&tokens) {
        js.set_static(target, "maxTokens", &tokens)?;
    }
    Ok(())
}
