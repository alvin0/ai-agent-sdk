use super::session_config::hook;
use crate::js_glue::{
    Js, JsResult, Type,
    callback::callback_with,
    promise::{Deferred, Scope, promise, settle, start},
    session::freeze,
};

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let registrations = js.get(args, "0")?;
    let resources = js.get(args, "1")?;
    let hooks = js.get(args, "2")?;
    let abort = js.call(&js.get(&resources, "platform")?, "controller", &[])?;
    let state = js.record(&[
        ("registrations", registrations),
        ("resources", resources),
        ("hooks", hooks),
        ("abort", abort),
    ])?;
    let ready = callback_with(js, &state, |js, state, args| {
        let exporter = Exporters { js, state };
        let (deadline, caller) = arguments(js, args);
        exporter.ready(deadline, caller)
    })?;
    let close = callback_with(js, &state, |js, state, args| {
        let exporter = Exporters { js, state };
        exporter.close(arguments(js, args).0)
    })?;
    js.record(&[("ready", ready), ("close", close)])
}

fn arguments<J: Js>(js: J, args: &[J::Value]) -> (J::Value, J::Value) {
    (
        args.first().cloned().unwrap_or_else(|| js.undefined()),
        args.get(1).cloned().unwrap_or_else(|| js.undefined()),
    )
}

struct Exporters<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Exporters<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn ready(self, deadline: J::Value, caller: J::Value) -> JsResult<J> {
        let js = self.js;
        let previous = self.get("readiness")?;
        if !js.is_undefined(&previous) {
            return Ok(previous);
        }
        let state = self.state.clone();
        let task = promise(js, |scope| async move { self.start(&scope, deadline, caller).await })?;
        js.set(&state, "readiness", &task)?;
        js.call(&task, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        Ok(task)
    }

    async fn start(&self, scope: &Scope<J>, deadline: J::Value, caller: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut signals = vec![js.get(&self.get("abort")?, "signal")?];
        if !js.is_undefined(&caller) {
            signals.push(caller);
        }
        let cancellation = js.call(&self.get("resources")?, "cancellation", &[js.array(&signals)?])?;
        let result = async {
            let facts = js.get(&self.get("registrations")?, "length")?;
            let signal = js.get(&cancellation, "signal")?;
            self.task(scope, ("exporterReady", facts), (deadline, signal)).await?;
            Ok(js.undefined())
        }
        .await;
        let result = result.or_else(|error| {
            let error = js.caught(error)?;
            if js.type_of(&error) == Type::Object && js.has(&error, "failureCode")? {
                return Err(
                    js.throw(js.construct(&js.get(&self.get("hooks")?, "AgentRuntimeConstructionError")?, &[error])?)
                );
            }
            Err(js.throw(error))
        });
        js.call(&cancellation, "dispose", &[])?;
        result
    }

    fn close(self, deadline: J::Value) -> JsResult<J> {
        let js = self.js;
        let previous = self.get("closing")?;
        if !js.is_undefined(&previous) {
            return Ok(previous);
        }
        let Deferred {
            promise,
            resolve,
            reject,
        } = Deferred::new(js)?;
        js.set(&self.state, "closing", &promise)?;
        js.call(
            &self.get("abort")?,
            "abort",
            &[js.new_instance("Error", &[js.string("Runtime exporters are closing")])?],
        )?;
        start(
            js,
            |scope| async move { self.shutdown(&scope, deadline).await },
            move |result| settle(js, &resolve, &reject, result),
        );
        Ok(promise)
    }

    async fn shutdown(&self, scope: &Scope<J>, deadline: J::Value) -> JsResult<J> {
        let js = self.js;
        let owned =
            js.function(move |[row, _, _]| Ok(js.boolean(js.equal(&js.get(&row, "ownership")?, &js.string("owned")))))?;
        let facts = js.call(&self.get("registrations")?, "map", &[owned])?;
        let rows = self
            .task(scope, ("exporterClose", facts), (deadline, js.undefined()))
            .await?;
        for row in js.elements(&rows)? {
            let error = js.get(&row, "error")?;
            if !js.is_undefined(&error) {
                freeze(js, error)?;
            }
            freeze(js, row)?;
        }
        freeze(js, rows)
    }

    async fn task(
        &self,
        scope: &Scope<J>,
        (operation, facts): (&str, J::Value),
        (deadline, signal): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let callback_name = if operation == "exporterReady" {
            "ready"
        } else {
            "shutdown"
        };
        let data = js.record(&[
            ("state", self.state.clone()),
            ("deadline", deadline),
            ("signal", signal),
        ])?;
        let callback = callback_with(js, &data, move |js, data, args| {
            let exporter = Exporters {
                js,
                state: js.get(&data, "state")?,
            };
            let index = js.global_call("String", &[arguments(js, args).0])?;
            exporter.effect(data, callback_name, js.text(&index).unwrap_or_default())
        })?;
        let result = hook(
            js,
            &self.get("hooks")?,
            "compositionTask",
            &[js.string(operation), facts, js.string(callback_name), callback],
        );
        scope.wait_result(result).await
    }

    fn effect(self, data: J::Value, method: &'static str, index: String) -> JsResult<J> {
        let js = self.js;
        promise(js, |scope| async move {
            match self.at_deadline(&scope, &data, (method, &index)).await {
                Ok(_) => Ok(js.null()),
                Err(error) => self.deadline_failure(error),
            }
        })
    }

    fn deadline_failure(&self, error: J::Error) -> JsResult<J> {
        let js = self.js;
        let error = js.caught(error)?;
        if js.is_instance(&error, &js.get(&self.get("hooks")?, "BoundaryFailure")?)? {
            js.get(&error, "reason")
        } else {
            Ok(js.string("failed"))
        }
    }

    async fn at_deadline(&self, scope: &Scope<J>, data: &J::Value, (method, index): (&str, &str)) -> JsResult<J> {
        let js = self.js;
        let exporter = js.get(&js.get(&self.get("registrations")?, index)?, "exporter")?;
        let mut args = vec![self.get("resources")?, js.get(data, "deadline")?];
        if method == "ready" {
            let callback = callback_with(js, &exporter, |js, exporter, args| {
                js.opt_call(&exporter, "ready", &[arguments(js, args).0])
            })?;
            args.extend([callback, js.record(&[("caller", js.get(data, "signal")?)])?]);
        } else {
            if js.is_undefined(&js.get(&exporter, "shutdown")?) {
                return Ok(js.undefined());
            }
            args.push(js.get(&exporter, "shutdown")?);
        }
        scope
            .wait_result(hook(js, &self.get("hooks")?, "atDeadline", &args))
            .await
    }
}
