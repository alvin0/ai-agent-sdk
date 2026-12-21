use super::{Js, JsResult, overlay};
use crate::js_glue::{
    Type,
    callback::bind_callback,
    promise::{Scope, promise},
};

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
        promise(js, move |scope| Execution { js, state, call }.run(scope, local))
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

    fn aborted(&self) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.get(&self.signal()?, "aborted")?))
    }

    async fn run(self, scope: Scope<J>, local: J::Value) -> JsResult<J> {
        let js = self.js;
        let operation = self.operation()?;
        if self.aborted()? {
            return Err(self.fatal("execution cancelled", "TOOL_ABORTED")?);
        }
        let claim = self.get("claim")?;
        if !js.is_undefined(&claim) {
            let previous = self.claim(&scope, &operation, &claim).await?;
            if !js.equal(&js.get(&previous, "status")?, &js.string("claimed")) {
                return self.recover(&previous, &operation);
            }
        }
        if self.aborted()? {
            return Err(self.fatal(
                "execution cancelled after claim; reconcile operation",
                "OPERATION_OUTCOME_UNKNOWN",
            )?);
        }
        let request = overlay(js, operation.clone(), &[("signal", self.signal()?)])?;
        let executed = js.invoke(&self.get("execute")?, &js.undefined(), &[request, local]);
        let result = scope.wait_result(executed).await?;
        let complete = self.get("complete")?;
        let completion = if js.nullish(&complete) {
            Ok(js.undefined())
        } else {
            js.invoke(&complete, &js.undefined(), &[operation, result.clone(), self.signal()?])
        };
        scope.wait_result(completion).await?;
        Ok(result)
    }

    fn operation(&self) -> JsResult<J> {
        let js = self.js;
        let id = js.invoke(
            &self.get("identifier")?,
            &js.undefined(),
            std::slice::from_ref(&self.call),
        )?;
        let valid = js.type_of(&id) == Type::String
            && js
                .numeric(&js.get(&id, "length")?)
                .is_some_and(|length| (1.0..=512.0).contains(&length));
        if !valid {
            return Err(self.fatal("invalid operation identity", "INVALID_OPERATION_ID")?);
        }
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

    async fn claim(&self, scope: &Scope<J>, operation: &J::Value, claim: &J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.truthy(&self.hook("isJsonValue", &[js.get(operation, "args")?])?)
            || !js.truthy(&self.hook("isJsonValue", &[js.get(operation, "identity")?])?)
        {
            return Err(self.fatal(
                "durable operation input must be lossless JSON",
                "INVALID_OPERATION_INPUT",
            )?);
        }
        scope
            .wait_result(js.invoke(claim, &js.undefined(), &[operation.clone(), self.signal()?]))
            .await
    }

    fn recover(&self, previous: &J::Value, operation: &J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.equal(
            &canonical(js, js.get(previous, "operation")?)?,
            &canonical(js, operation.clone())?,
        ) {
            return Err(self.fatal("operation identity conflicts with saved input", "OPERATION_ID_CONFLICT")?);
        }
        if js.equal(&js.get(previous, "status")?, &js.string("unknown")) {
            return Err(self.fatal(
                "operation outcome is unknown; reconcile before retrying",
                "OPERATION_OUTCOME_UNKNOWN",
            )?);
        }
        self.hook("detachedFrozen", &[js.get(previous, "result")?])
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
