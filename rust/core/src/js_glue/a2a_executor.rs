mod dispose;
mod execution;
mod linked;
pub use linked::a2a_link_bridge;
mod sessions;

use super::{Js, JsResult, callback::callback_with};
use std::slice::from_ref;

pub fn a2a_executor_bridge<J: Js>(js: J, action: &str, input: J::Value, hooks: J::Value) -> JsResult<J> {
    let mut instances = js.get(&hooks, "instances")?;
    if js.is_undefined(&instances) {
        instances = js.new_instance("WeakMap", &[])?;
        js.set(&hooks, "instances", &instances)?;
    }
    let instance = js.get(&input, "0")?;
    let first = js.get(&input, "1")?;
    if action == "init" {
        let state = initialize(js, instance.clone(), first, hooks)?;
        js.call(&instances, "set", &[instance, state])?;
        return Ok(js.undefined());
    }
    let state = js.call(&instances, "get", &[instance])?;
    let executor = Executor::new(js, state)?;
    match action {
        "execute" => executor.execute(first, js.get(&input, "2")?),
        "cancelTask" => executor.cancel(first, js.get(&input, "2")?),
        "dispose" => executor.dispose(first),
        "disposeWithReport" => executor.report_dispose(first),
        _ => Err(js.error("TypeError", "Unknown A2A executor bridge method")),
    }
}

struct Executor<J: Js> {
    js: J,
    state: J::Value,
    options: J::Value,
    hooks: J::Value,
    running: J::Value,
    sessions: J::Value,
}

impl<J: Js> Executor<J> {
    fn new(js: J, state: J::Value) -> JsResult<J, Self> {
        Ok(Self {
            js,
            options: js.get(&state, "options")?,
            hooks: js.get(&state, "hooks")?,
            running: js.get(&state, "running")?,
            sessions: js.get(&state, "sessions")?,
            state,
        })
    }

    fn state(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn write(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, value)
    }

    fn option(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.options, key)
    }

    fn limit(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state("limits")?, key)
    }

    fn helper(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        invoke(self.js, &self.hooks, key, args)
    }

    fn publish(&self, bus: &J::Value, kind: &str, payload: J::Value) -> JsResult<J> {
        let js = self.js;
        let event = js.call(&js.get(&self.hooks, "AgentEvent")?, kind, &[payload])?;
        js.call(bus, "publish", &[event])
    }

    fn publish_status(&self, bus: &J::Value, ids: [J::Value; 2], status: J::Value) -> JsResult<J> {
        let js = self.js;
        let [task, context] = ids;
        self.publish(
            bus,
            "statusUpdate",
            js.record(&[
                ("taskId", task),
                ("contextId", context),
                ("status", status),
                ("metadata", js.undefined()),
            ])?,
        )
    }

    fn operation(&self, name: &str) -> JsResult<J> {
        let js = self.js;
        self.helper(
            "beginA2AIntegrationOperation",
            &[self.option("logger")?, js.string("a2a-server"), js.string(name)],
        )
    }

    fn attempts_outcome(&self, operation: &J::Value, attempt: &J::Value, error: Option<&J::Value>) -> JsResult<J> {
        let js = self.js;
        if let Some(error) = error {
            let code = self.helper("a2aErrorCode", from_ref(error))?;
            js.call(attempt, "fail", from_ref(&code))?;
            js.call(operation, "fail", &[code])
        } else {
            js.call(attempt, "success", &[])?;
            js.call(operation, "success", &[])
        }
    }
}

fn initialize<J: Js>(js: J, instance: J::Value, options: J::Value, hooks: J::Value) -> JsResult<J> {
    if js.is_undefined(&js.get(&options, "registry")?) && js.is_undefined(&js.get(&options, "createSession")?) {
        return Err(js.error("TypeError", "A2A executor requires registry or createSession"));
    }
    let captured = js.object()?;
    js.spread(&captured, options.clone())?;
    if !js.is_undefined(&js.get(&options, "sessionOptions")?) {
        let value = invoke(
            js,
            &hooks,
            "snapshotSessionOptions",
            &[js.get(&options, "sessionOptions")?],
        )?;
        js.set(&captured, "sessionOptions", &value)?;
    }
    let options_snapshot = js.call(&js.global_value("Object")?, "freeze", &[captured])?;
    let limits = js.object()?;
    let server = crate::a2a::server::ServerOptions::default();
    for (name, fallback) in [
        ("maxSessions", f64::from(server.max_sessions)),
        ("maxRunningTasks", f64::from(server.max_running_tasks)),
        ("maxTasksPerSession", f64::from(server.max_tasks_per_session)),
        ("sessionTtlMs", f64::from(server.session_ttl_ms)),
        ("maxInputBytes", f64::from(server.max_input_bytes)),
        ("maxOutputBytes", f64::from(server.max_output_bytes)),
        ("disposeTimeoutMs", f64::from(server.dispose_timeout_ms)),
        ("taskTimeoutMs", f64::from(server.task_timeout_ms)),
        ("observerTimeoutMs", f64::from(server.observer_timeout_ms)),
    ] {
        let value = invoke(
            js,
            &hooks,
            "defaultLimit",
            &[js.get(&options, name)?, js.number(fallback), js.string(name)],
        )?;
        js.set(&limits, name, &value)?;
    }
    js.record(&[
        ("instance", instance),
        ("options", options_snapshot),
        ("hooks", hooks),
        ("limits", limits),
        ("sessions", js.new_instance("Map", &[])?),
        ("running", js.new_instance("Map", &[])?),
        ("disposed", js.boolean(false)),
    ])
}

fn invoke<J: Js>(js: J, hooks: &J::Value, key: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, key)?, &js.undefined(), args)
}

fn policy<J: Js>(js: J, operation: &str, args: &[J::Value]) -> JsResult<J> {
    let json = js.text(&js.stringify(js.array(args)?)?).unwrap_or_default();
    let result = crate::a2a::call_json(operation, &json).map_err(|message| js.error("Error", &message))?;
    js.parse(js.string(&result))
}

fn now<J: Js>(js: J) -> JsResult<J> {
    js.call(&js.global_value("Date")?, "now", &[])
}

fn map_values<J: Js>(js: J, map: &J::Value, method: &str) -> JsResult<J, Vec<J::Value>> {
    let values = js.call(map, method, &[])?;
    js.elements(&js.call(&js.global_value("Array")?, "from", &[values])?)
}

fn argument<J: Js>(js: J, args: &[J::Value]) -> J::Value {
    args.first().cloned().unwrap_or_else(|| js.undefined())
}

fn text<J: Js>(js: J, fragments: &[J::Value]) -> JsResult<J> {
    js.call(&js.string(""), "concat", fragments)
}
