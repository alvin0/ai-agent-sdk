mod child;
mod request;

use super::{Js, JsResult, Tools, as_text};
use crate::{
    agent_loop::program::Program,
    js_glue::{
        Type,
        promise::{Deferred, Scope, promise},
    },
};
use std::cell::RefCell;

pub(in crate::js_glue::agent) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let command = as_text(js, &js.get(args, "0")?)?;
    if command == "open" {
        return open(js, args, hooks);
    }
    let run = Tools {
        js,
        state: js.get(args, "1")?,
        hooks,
    };
    let value = js.get(args, "2")?;
    match command.as_str() {
        "close" => promise(
            js,
            move |scope| async move { run.close_program_port(&scope, value).await },
        ),
        "abort" => run.abort_program(value),
        "signal" => run.bind_signal(value),
        "conclusion" => {
            let name = run.transition("conclusion", js.null())?;
            Ok(if js.nullish(&name) { js.undefined() } else { name })
        }
        _ => Err(js.error("TypeError", "Unknown program tool operation")),
    }
}

fn open<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let run = Tools {
        js,
        state: js.object()?,
        hooks,
    };
    for (index, key) in [("1", "options"), ("2", "step"), ("3", "grant"), ("4", "outer")] {
        run.set(key, &js.get(args, index)?)?;
    }
    let grant = run.get("grant")?;
    let maximum = js.numeric(&js.get(&grant, "maxCalls")?).unwrap_or_default();
    let state = RefCell::new(Program::new(maximum));
    let transition = js.function(move |[operation, value, _]| {
        let operation = as_text(js, &operation)?;
        let encoded = js.text(&js.stringify(value)?).unwrap_or_default();
        let value = state
            .borrow_mut()
            .binding(&operation, &encoded)
            .map_err(|error| js.error("SyntaxError", &error.to_string()))?;
        js.parse(js.string(&value))
    })?;
    run.set("transition", &transition)?;
    run.set("shutdown", &js.new_instance("AbortController", &[])?)?;
    let waits = js.get(&run.get("outer")?, "waits")?;
    let waits = if js.nullish(&waits) {
        run.construct("ProgramWaits", &[])?
    } else {
        waits
    };
    run.set("waits", &waits)?;
    let port = run.port(&grant, &waits)?;
    run.set("port", &port)?;
    Ok(run.state)
}

impl<J: Js> Tools<J> {
    fn port(&self, grant: &J::Value, waits: &J::Value) -> JsResult<J> {
        let js = self.js;
        let values = js.call(&js.get(grant, "tools")?, "values", &[])?;
        let values = js.call(&js.global_value("Array")?, "from", &[values])?;
        let mut catalog = Vec::new();
        for tool in js.elements(&values)? {
            if js.truthy(&tool) {
                catalog.push(self.hook("describe", &[tool])?);
            }
        }
        self.set("catalog", &self.freeze(js.array(&catalog)?)?)?;
        let hooks = self.hooks.clone();
        let call = js.function5(move |[state, name, args, options, _]| {
            let program = Self {
                js,
                state,
                hooks: hooks.clone(),
            };
            promise(js, move |scope| async move {
                let retain = js.equal(&js.opt_get(&options, "retain")?, &js.boolean(true));
                program.request_child(&scope, (name, args), retain).await
            })
        })?;
        let call = js.bind_private(&call, &[js.undefined(), self.state.clone()])?;
        let port = js.record(&[
            ("call", call),
            ("experimentalOnWait", js.get(waits, "subscribe")?),
            ("catalog", self.effect("catalog", |run, _, _| run.get("catalog"))?),
            ("load", self.effect("load", |run, _, handle| run.load(handle))?),
            (
                "release",
                self.effect("release", |run, _, handle| run.release_handle(handle))?,
            ),
        ])?;
        self.freeze(port)
    }

    fn transition(&self, operation: &str, value: J::Value) -> JsResult<J> {
        self.js
            .call(&self.state, "transition", &[self.js.string(operation), value])
    }

    fn unbind(&self) -> JsResult<J, ()> {
        let js = self.js;
        let binding = self.get("binding")?;
        if !js.is_undefined(&binding) {
            js.unlisten(&js.get(&binding, "signal")?, &js.get(&binding, "listener")?)?;
            self.set("binding", &js.undefined())?;
        }
        Ok(())
    }

    fn bind_signal(&self, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        self.unbind()?;
        if self.flag(&signal, "aborted")? {
            return self.abort_program(js.get(&signal, "reason")?);
        }
        let hooks = self.hooks.clone();
        let abort = js.function(move |[state, signal, _]| {
            let program = Self {
                js,
                state,
                hooks: hooks.clone(),
            };
            program.abort_program(js.get(&signal, "reason")?)
        })?;
        let listener = js.bind_private(&abort, &[js.undefined(), self.state.clone(), signal.clone()])?;
        self.set(
            "binding",
            &js.record(&[("signal", signal.clone()), ("listener", listener.clone())])?,
        )?;
        js.listen(&signal, &listener)?;
        Ok(js.undefined())
    }

    fn abort_program(&self, reason: J::Value) -> JsResult<J> {
        let js = self.js;
        self.unbind()?;
        self.transition("abort", js.null())?;
        js.call(&self.get("shutdown")?, "abort", &[reason])
    }

    async fn close_program_port(&self, scope: &Scope<J>, timeout: J::Value) -> JsResult<J> {
        let js = self.js;
        self.unbind()?;
        self.transition("close", js.null())?;
        js.call(
            &self.get("shutdown")?,
            "abort",
            &[js.new_instance("Error", &[js.string("program closed")])?],
        )?;
        let in_flight = self.get("inFlight")?;
        if js.is_undefined(&in_flight) {
            return Ok(js.boolean(true));
        }
        settle_within(js, scope, in_flight, timeout).await
    }

    fn fatal_error(&self, error: J::Value, event: &str) -> JsResult<J> {
        let js = self.js;
        let mut fatal = self.get("fatal")?;
        if js.nullish(&fatal) {
            let message = self.hook("messageOf", std::slice::from_ref(&error))?;
            let code = self.hook("errorCode", std::slice::from_ref(&error))?;
            let options = js.record(&[("cause", error)])?;
            fatal = js.call(&js.get(&self.hooks, "ToolError")?, "fatal", &[message, code, options])?;
            self.set("fatal", &fatal)?;
        }
        self.transition(event, js.null())?;
        Ok(fatal)
    }

    fn owner_name(&self) -> JsResult<J> {
        self.js.get(&self.js.get(&self.get("outer")?, "call")?, "toolName")
    }

    fn release_handle(&self, handle: J::Value) -> JsResult<J> {
        let js = self.js;
        let store = js.get(&self.get("step")?, "programResults")?;
        if js.nullish(&store) {
            return Ok(js.boolean(false));
        }
        let released = js.call(&store, "release", &[handle, self.owner_name()?])?;
        Ok(js.boolean(js.equal(&released, &js.boolean(true))))
    }

    fn unavailable(&self, value: J::Value) -> JsResult<J> {
        self.freeze(self.hook("agentPolicy", &[self.js.string("loopProgramLoaded"), value])?)
    }

    fn load(&self, handle: J::Value) -> JsResult<J> {
        let js = self.js;
        let step = self.get("step")?;
        let store = js.get(&step, "programResults")?;
        if js.type_of(&handle) != Type::String
            || js.is_undefined(&store)
            || !js.truthy(&self.transition("available", js.null())?)
        {
            return self.unavailable(js.null());
        }
        match self.load_record(handle, store, step) {
            Ok(value) => Ok(value),
            Err(error) => Err(js.throw(self.fatal_error(js.caught(error)?, "authority")?)),
        }
    }

    fn load_record(&self, handle: J::Value, store: J::Value, step: J::Value) -> JsResult<J> {
        let js = self.js;
        let lookup = js.function(move |[step, name, _]| js.call(&js.get(&step, "programCatalog")?, "get", &[name]))?;
        let lookup = js.bind_private(&lookup, &[js.undefined(), step])?;
        let loaded = js.call(&store, "load", &[handle, self.owner_name()?, lookup])?;
        if js.equal(&js.get(&loaded, "kind")?, &js.string("unavailable")) {
            return self.unavailable(js.get(&loaded, "reason")?);
        }
        self.freeze(js.record(&[
            ("ok", js.boolean(true)),
            ("value", js.get(&loaded, "value")?),
            ("schema", js.get(&loaded, "schema")?),
            ("provenance", js.get(&loaded, "provenance")?),
        ])?)
    }
}

async fn settle_within<J: Js>(js: J, scope: &Scope<J>, pending: J::Value, timeout: J::Value) -> JsResult<J> {
    let delay = js
        .numeric(&timeout)
        .filter(|value| value.is_finite() && *value > 0.0)
        .ok_or_else(|| js.error("RangeError", "settlement timeoutMs must be a positive finite number"))?;
    let settled = js.function(move |_| Ok(js.boolean(true)))?;
    let settled = js.call(&pending, "then", &[settled.clone(), settled])?;
    let expired = Deferred::new(js)?;
    let expire = js.function(move |[resolve, _, _]| js.invoke(&resolve, &js.undefined(), &[js.boolean(false)]))?;
    let expire = js.bind_private(&expire, &[js.undefined(), expired.resolve])?;
    let timer = js.timer(delay, &expire)?;
    let race = js.call(
        &js.global_value("Promise")?,
        "race",
        &[js.array(&[settled, expired.promise])?],
    );
    let result = scope.wait_result(race).await;
    js.clear_timer(timer)?;
    result
}
