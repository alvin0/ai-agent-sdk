use super::{Js, JsResult, overlay};
use crate::js_glue::{
    Type,
    callback::bind_callback,
    promise::{Scope, promise},
};
use crate::run_engine::execution::drive::{Port, Receipt, Rejection, drive};

pub(super) fn create<J: Js>(js: J, options: &J::Value, hooks: J::Value) -> JsResult<J> {
    let backend = js.get(options, "backend")?;
    let backend = if js.nullish(&backend) {
        js.get(&hooks, "localToolExecutionBackend")?
    } else {
        backend
    };
    let execute = bind(js, &backend, "execute")?;
    let identity = js.call(&hooks, "detachedFrozen", &[js.get(options, "identity")?])?;
    let identifier = js.get(options, "operationId")?;
    let store = js.get(options, "store")?;
    let claim = bind(js, &store, "claim")?;
    let complete = bind(js, &store, "complete")?;
    let name = js.call(&js.string("execution:"), "concat", &[js.get(&backend, "id")?])?;
    let state = js.record(&[
        ("hooks", hooks),
        ("execute", execute),
        ("identity", identity),
        ("identifier", identifier),
        ("claim", claim),
        ("complete", complete),
    ])?;
    let around = bind_callback(js, &state, move |[state, call, local]| {
        promise(js, move |scope| {
            drive(Execution {
                js,
                state,
                call,
                scope,
                local,
            })
        })
    })?;
    js.call(
        &js.global_value("Object")?,
        "freeze",
        &[js.record(&[("name", name), ("around", around)])?],
    )
}

fn bind<J: Js>(js: J, receiver: &J::Value, key: &str) -> JsResult<J> {
    if js.nullish(receiver) {
        return Ok(js.undefined());
    }
    js.call(&js.get(receiver, key)?, "bind", std::slice::from_ref(receiver))
}

struct Execution<J: Js> {
    js: J,
    state: J::Value,
    call: J::Value,
    scope: Scope<J>,
    local: J::Value,
}

impl<J: Js> Execution<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("hooks")?, name, args)
    }

    fn fatal(&self, message: &str, code: &str) -> JsResult<J, J::Error> {
        let js = self.js;
        let class = js.get(&self.get("hooks")?, "ToolError")?;
        Ok(js.throw(js.call(&class, "fatal", &[js.string(message), js.string(code)])?))
    }

    fn signal(&self) -> JsResult<J> {
        self.js.get(&self.call, "signal")
    }
}

impl<J: Js> Port for Execution<J> {
    type Error = J::Error;
    type Id = J::Value;
    type Operation = J::Value;
    type Reply = J::Value;
    type Saved = J::Value;

    fn reject(&self, why: Rejection) -> J::Error {
        let (code, message) = why.diagnostic();
        match self.fatal(message, code) {
            Ok(error) | Err(error) => error,
        }
    }

    fn identifier(&self) -> JsResult<J, (J::Value, Option<f64>)> {
        let js = self.js;
        let id = js.invoke(
            &self.get("identifier")?,
            &js.undefined(),
            std::slice::from_ref(&self.call),
        )?;
        let units = (js.type_of(&id) == Type::String)
            .then(|| js.string_units(&id))
            .flatten();
        Ok((id, units))
    }

    fn snapshot(&self, id: J::Value) -> JsResult<J> {
        let js = self.js;
        self.hook(
            "detachedFrozen",
            &[js.record(&[
                ("operationId", id),
                ("toolName", js.get(&self.call, "toolName")?),
                ("args", js.get(&self.call, "args")?),
                ("identity", self.get("identity")?),
            ])?],
        )
    }

    fn aborted(&self) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.get(&self.signal()?, "aborted")?))
    }

    fn durable(&self) -> JsResult<J, bool> {
        Ok(!self.js.is_undefined(&self.get("claim")?))
    }

    fn lossless(&self, operation: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        Ok(js.truthy(&self.hook("isJsonValue", &[js.get(operation, "args")?])?)
            && js.truthy(&self.hook("isJsonValue", &[js.get(operation, "identity")?])?))
    }

    async fn claim(&mut self, operation: &J::Value) -> JsResult<J, Receipt<J::Value>> {
        let js = self.js;
        let call = js.invoke(
            &self.get("claim")?,
            &js.undefined(),
            &[operation.clone(), self.signal()?],
        );
        let previous = self.scope.wait_result(call).await?;
        if js.equal(&js.get(&previous, "status")?, &js.string("claimed")) {
            Ok(Receipt::Claimed)
        } else {
            Ok(Receipt::Saved(previous))
        }
    }

    fn matches(&self, operation: &J::Value, old: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        Ok(js.equal(
            &canonical(js, js.get(old, "operation")?)?,
            &canonical(js, operation.clone())?,
        ))
    }

    fn recovered(&self, old: J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        if js.equal(&js.get(&old, "status")?, &js.string("unknown")) {
            return Ok(None);
        }
        self.hook("detachedFrozen", &[js.get(&old, "result")?]).map(Some)
    }

    async fn execute(&mut self, operation: &J::Value) -> JsResult<J> {
        let js = self.js;
        let request = overlay(js, operation.clone(), &[("signal", self.signal()?)])?;
        let call = js.invoke(&self.get("execute")?, &js.undefined(), &[request, self.local.clone()]);
        self.scope.wait_result(call).await
    }

    async fn complete(&mut self, operation: &J::Value, reply: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let complete = self.get("complete")?;
        let result = if js.nullish(&complete) {
            Ok(js.undefined())
        } else {
            js.invoke(
                &complete,
                &js.undefined(),
                &[operation.clone(), reply.clone(), self.signal()?],
            )
        };
        self.scope.wait_result(result).await?;
        Ok(())
    }
}

fn canonical<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.is_undefined(&value) {
        return Ok(js.string("undefined"));
    }
    if js.type_of(&value) != Type::Object {
        return js.call(&js.global_value("JSON")?, "stringify", &[value]);
    }
    if js.is_array(&value)? {
        let map = js.function(move |[value, _, _]| canonical(js, value))?;
        let parts = js.call(&value, "map", &[map])?;
        let contents = js.call(&parts, "join", &[js.string(",")])?;
        return js.call(&js.string("["), "concat", &[contents, js.string("]")]);
    }
    let keys = js.call(&js.global_value("Object")?, "keys", std::slice::from_ref(&value))?;
    let keys = js.call(&keys, "sort", &[])?;
    let map = bind_callback(js, &value, move |[value, key, _]| {
        let encoded = js.stringify(key.clone())?;
        let property = js.call(&js.global_value("Reflect")?, "get", &[value, key])?;
        js.call(&encoded, "concat", &[js.string(":"), canonical(js, property)?])
    })?;
    let parts = js.call(&keys, "map", &[map])?;
    let contents = js.call(&parts, "join", &[js.string(",")])?;
    js.call(&js.string("{"), "concat", &[contents, js.string("}")])
}
