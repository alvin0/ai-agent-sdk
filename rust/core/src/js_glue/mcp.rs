mod c1c_catalog_policy;
mod close;
mod connection;
mod http;
mod operation_host;
mod operations;
mod startup;
mod surface;
mod surface_auth;
mod surface_catalog;
mod surface_catalog_batch;
mod surface_tools;

use super::{Js, JsResult, callback::callback_with};
use std::slice::from_ref;

pub fn mcp_bridge<J: Js>(js: J, operation: &str, input: J::Value, hooks: J::Value) -> JsResult<J> {
    if matches!(operation, "operationScope" | "operationDeadline" | "operationRace") {
        return operation_host::dispatch(js, operation, &input, hooks);
    }
    if operation == "surface" {
        return surface::dispatch(js, &input, hooks);
    }
    if operation == "connectGeneration" {
        return startup::open(js, &input, hooks);
    }
    if matches!(
        operation,
        "snapshotHttpSecurity"
            | "validateHttpEndpoint"
            | "guardedHttpFetch"
            | "mergeHttpHeaders"
            | "createHttpClient"
            | "connectHttpClient"
    ) {
        return http::dispatch(js, operation, &input, hooks);
    }
    let mut instances = js.get(&hooks, "instances")?;
    if js.is_undefined(&instances) {
        instances = js.new_instance("WeakMap", &[])?;
        js.set(&hooks, "instances", &instances)?;
    }
    let instance = js.get(&input, "0")?;
    if operation == "state" {
        let state = js.call_static(&instances, "get", &[instance])?;
        return js.get_static(&js.get_static(&state, "host")?, "currentState");
    }
    let args = js.get(&input, "1")?;
    if operation == "init" {
        let state = connection::initialize(js, &instance, &args, hooks)?;
        js.call(&instances, "set", &[instance, state])?;
        return Ok(js.undefined());
    }
    let state = js.call(&instances, "get", &[instance])?;
    let client = Client::new(js, state)?;
    match operation {
        "snapshot" => client.snapshot(js.get(&args, "0")?),
        "connect" => client.connect(),
        "withClient" => client.with_client(js.get(&args, "0")?),
        "refreshTools" => client.refresh_tools(js.get(&args, "0")?),
        "finishOAuth" => client.finish_oauth(js.get(&args, "0")?, js.get(&args, "1")?),
        "close" => client.close_void(),
        "closeWithReport" => client.close_with_report(js.get(&args, "0")?),
        _ => Err(js.error("TypeError", "Unknown MCP client bridge method")),
    }
}

struct Client<J: Js> {
    js: J,
    state: J::Value,
    hooks: J::Value,
    host: J::Value,
}

impl<J: Js> Client<J> {
    fn new(js: J, state: J::Value) -> JsResult<J, Self> {
        Ok(Self {
            js,
            hooks: js.get(&state, "hooks")?,
            host: js.get(&state, "host")?,
            state,
        })
    }

    fn method(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&self.hooks, name)?, &js.undefined(), args)
    }

    fn public_call(&self, method: &str) -> JsResult<J> {
        self.js.call(&self.read("instance")?, method, &[])
    }

    fn read(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.state, name)
    }

    fn write(&self, name: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, name, value)
    }

    fn host_field(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.host, name)
    }

    fn name(&self) -> JsResult<J> {
        self.js.get(&self.read("instance")?, "serverName")
    }

    fn closed(&self) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.read("closed")?))
    }

    fn with_callback(&self, callback: impl Fn(Self, &[J::Value]) -> JsResult<J> + 'static) -> JsResult<J> {
        callback_with(self.js, &self.state, move |js, state, args| {
            callback(Self::new(js, state)?, args)
        })
    }
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

fn arg<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}

fn invoke<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

fn policy<J: Js>(js: J, operation: &str, facts: J::Value) -> JsResult<J> {
    let facts = js.text(&js.stringify(facts)?).unwrap_or_default();
    let output = crate::mcp::dispatch_json(operation, &facts).map_err(|error| js.error("Error", &error.to_string()))?;
    let output = js.parse(js.string(&output))?;
    if js.has(&output, "Ok")? {
        return js.get(&output, "Ok");
    }
    let error = js.get(&output, "Err")?;
    let name = js.text(&js.get(&error, "name")?).unwrap_or_default();
    let class = match name.as_str() {
        "TypeError" => "TypeError",
        "RangeError" => "RangeError",
        _ => "Error",
    };
    Err(js.throw(js.new_instance(class, &[js.get(&error, "message")?])?))
}

fn text<J: Js>(js: J, fragments: &[J::Value]) -> JsResult<J> {
    js.call(&js.string(""), "concat", fragments)
}
