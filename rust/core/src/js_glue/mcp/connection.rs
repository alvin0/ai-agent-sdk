use super::{Client, Js, JsResult, arg, callback_with, freeze, from_ref, invoke, policy, text};
use crate::mcp::ReconnectPlan;

pub(super) fn initialize<J: Js>(js: J, instance: &J::Value, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let options = js.get(args, "0")?;
    let transport = js.get(args, "1")?;
    let runtime = js.get(args, "2")?;
    invoke(js, &hooks, "assertServerName", &[js.get(&options, "serverName")?])?;
    let limits = capture_limits(js, &hooks, &options)?;
    let filter = invoke(js, &hooks, "snapshotToolFilter", &[js.get(&options, "toolFilter")?])?;
    let reconnect = invoke(
        js,
        &hooks,
        "resolveMcpReconnectOptions",
        &[js.get(&options, "reconnect")?],
    )?;
    let policy = invoke(js, &hooks, "createMcpPolicy", from_ref(&reconnect))?;
    let lifecycle = invoke(js, &hooks, "snapshotLifecycleOptions", &[options.clone(), filter])?;
    let registry = js.construct(&js.get(&hooks, "ToolRegistry")?, &[])?;
    let runtime = capture_runtime(js, &runtime)?;
    let name = js.get(&options, "serverName")?;
    js.set(instance, "serverName", &name)?;
    js.set(instance, "id", &js.get(&options, "serverName")?)?;
    js.set(instance, "tools", &registry)?;
    let current_state = freeze(
        js,
        js.record(&[
            ("status", js.string("idle")),
            ("serverName", js.get(&options, "serverName")?),
            ("attempt", js.number(0.0)),
            ("catalogRevision", js.number(0.0)),
        ])?,
    )?;
    let host = js.record(&[
        ("serverName", name),
        ("options", lifecycle),
        ("transportFactory", transport),
        ("registry", registry),
        ("toolDisposers", js.array(&[])?),
        ("pendingAuthorization", js.undefined()),
        ("syncTail", resolved(js)?),
        ("pendingToolSyncs", js.number(0.0)),
        ("catalogRevision", js.number(0.0)),
        ("currentState", current_state),
    ])?;
    js.spread(&host, runtime)?;
    js.copy_except(&host, &limits, &["closeTimeoutMs"])?;
    let state = js.record(&[
        ("instance", instance.clone()),
        ("hooks", hooks),
        ("host", host),
        ("closeTimeoutMs", js.get(&limits, "closeTimeoutMs")?),
        ("reconnect", reconnect),
        ("policy", policy),
        ("generations", js.new_instance("WeakMap", &[])?),
        ("closed", js.boolean(false)),
    ])?;
    Client::new(js, state.clone())?.install_host()?;
    Ok(state)
}

fn capture_runtime<J: Js>(js: J, runtime: &J::Value) -> JsResult<J> {
    js.record(&[
        ("fallbackTransportFactory", js.get(runtime, "fallbackTransportFactory")?),
        (
            "authenticationKind",
            default(js, js.get(runtime, "authenticationKind")?, || Ok(js.string("unknown")))?,
        ),
        (
            "integrationFamily",
            default(js, js.get(runtime, "integrationFamily")?, || {
                Ok(js.string("mcp-http-client"))
            })?,
        ),
    ])
}

fn capture_limits<J: Js>(js: J, hooks: &J::Value, options: &J::Value) -> JsResult<J> {
    let defaults = js.get(hooks, "defaults")?;
    let validate = |field, validation| {
        let value = default(js, js.get(options, field)?, || js.get(&defaults, field))?;
        invoke(js, hooks, validation, &[value, js.string(field)])
    };
    js.record(&[
        (
            "toolCallTimeoutMs",
            validate("toolCallTimeoutMs", "timeoutMilliseconds")?,
        ),
        (
            "operationTimeoutMs",
            validate("operationTimeoutMs", "timeoutMilliseconds")?,
        ),
        ("closeTimeoutMs", validate("closeTimeoutMs", "timeoutMilliseconds")?),
        ("maxTools", validate("maxTools", "positiveSafeInteger")?),
        ("maxCatalogBytes", validate("maxCatalogBytes", "positiveSafeInteger")?),
        (
            "maxToolResultBytes",
            validate("maxToolResultBytes", "positiveSafeInteger")?,
        ),
    ])
}

fn default<J: Js>(js: J, value: J::Value, fallback: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    if js.nullish(&value) { fallback() } else { Ok(value) }
}

fn resolved<J: Js>(js: J) -> JsResult<J> {
    js.call(&js.global_value("Promise")?, "resolve", &[])
}

type HostMethod<J> = fn(Client<J>, &[<J as Js>::Value]) -> JsResult<J>;

impl<J: Js> Client<J> {
    fn install_host(&self) -> JsResult<J, ()> {
        let js = self.js;
        let get_current = self.with_callback(|client, _| client.read("current"))?;
        let set_current = self.with_callback(|client, args| {
            client.replace_generation(arg(client.js, args, 0))?;
            Ok(client.js.undefined())
        })?;
        let get_closed = self.with_callback(|client, _| client.read("closed"))?;
        let get_attempts = self.with_callback(|client, _| client.attempts())?;
        let object = js.global_value("Object")?;
        for (key, get, set) in [
            ("current", get_current, set_current),
            ("closed", get_closed, js.undefined()),
            ("reconnectAttempts", get_attempts, js.undefined()),
        ] {
            let desc = js.record(&[
                ("get", get),
                ("set", set),
                ("enumerable", js.boolean(true)),
                ("configurable", js.boolean(true)),
            ])?;
            js.call(&object, "defineProperty", &[self.host.clone(), js.string(key), desc])?;
        }
        let accept = crate::js_glue::callback::bind_callback(js, &self.state, move |[state, generation, _]| {
            Ok(js.boolean(accepted(js, &state, &generation)?))
        })?;
        js.set_static(&self.host, "acceptsGeneration", &accept)?;
        let methods: [(&str, HostMethod<J>); 5] = [
            ("markConnected", |client, args| {
                client.js.opt_call(&client.read("policy")?, "markConnected", args)
            }),
            ("generationDown", |client, args| {
                client.generation_down(arg(client.js, args, 0))
            }),
            ("scheduleReconnect", |client, args| {
                client.schedule_reconnect(arg(client.js, args, 0))
            }),
            ("closeGeneration", |client, args| {
                client.close_generation(arg(client.js, args, 0))
            }),
            ("publish", |client, args| {
                client.publish([
                    arg(client.js, args, 0),
                    arg(client.js, args, 1),
                    arg(client.js, args, 2),
                    arg(client.js, args, 3),
                ])
            }),
        ];
        for (name, callback) in methods {
            js.set(&self.host, name, &self.with_callback(callback)?)?;
        }
        Ok(())
    }

    pub(super) fn attempts(&self) -> JsResult<J> {
        let js = self.js;
        let value = js.opt_get(&self.read("policy")?, "reconnectAttempts")?;
        default(js, value, || js.get(&self.host_field("currentState")?, "attempt"))
    }

    pub(super) fn replace_generation(&self, generation: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if js.equal(&self.read("current")?, &generation) {
            return Ok(());
        }
        self.write("current", &generation)?;
        let active = !js.is_undefined(&generation);
        let token = js.opt_call(&self.read("policy")?, "setGeneration", &[js.boolean(active)])?;
        if active {
            let token = default(js, token, || Ok(js.number(0.0)))?;
            js.call(&self.read("generations")?, "set", &[generation, token])?;
        }
        Ok(())
    }

    pub(super) fn snapshot(&self, options: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(&js.get(&options, "signal")?, "throwIfAborted", &[])?;
        let revision = js.global_call("String", &[self.host_field("catalogRevision")?])?;
        let registry = self.host_field("registry")?;
        let names = js.call(&registry, "names", &[])?;
        let mut tools = Vec::new();
        for name in js.elements(&names)? {
            tools.push(js.call(&registry, "get", &[name])?);
        }
        freeze(
            js,
            js.record(&[("revision", revision), ("tools", freeze(js, js.array(&tools)?)?)])?,
        )
    }

    pub(super) fn connect(&self) -> JsResult<J> {
        let js = self.js;
        let action = match self.admit_connection() {
            Ok(action) => action,
            Err(error) => return js.call(&js.global_value("Promise")?, "reject", &[js.caught(error)?]),
        };
        match js.text(&action).as_deref() {
            Some("ready") => resolved(js),
            Some("join") => self.read("connecting"),
            _ => self.open_connection(js.equal(&action, &js.string("reconnect"))),
        }
    }

    fn admit_connection(&self) -> JsResult<J> {
        let js = self.js;
        policy(
            js,
            "connectAdmission",
            js.record(&[
                ("serverName", self.name()?),
                ("closed", js.boolean(self.closed()?)),
                ("active", js.boolean(!js.is_undefined(&self.read("current")?))),
                ("status", js.get(&self.host_field("currentState")?, "status")?),
                (
                    "pending",
                    js.boolean(!js.is_undefined(&self.host_field("pendingAuthorization")?)),
                ),
                ("connecting", js.boolean(!js.is_undefined(&self.read("connecting")?))),
            ])?,
        )
    }

    fn open_connection(&self, reconnect: bool) -> JsResult<J> {
        let js = self.js;
        self.cancel_reconnect()?;
        let attempt = self.method("connectGeneration", &[self.host.clone(), js.boolean(reconnect)])?;
        let reference = js.record(&[("state", self.state.clone())])?;
        let clear = callback_with(js, &reference, |js, data, _| {
            let state = js.get(&data, "state")?;
            if js.equal(&js.get(&state, "connecting")?, &js.get(&data, "tracked")?) {
                js.set(&state, "connecting", &js.undefined())?;
            }
            js.set(&data, "tracked", &js.undefined())?;
            Ok(js.undefined())
        })?;
        let tracked = js.call(&attempt, "finally", &[clear])?;
        js.define(&reference, "tracked", &tracked)?;
        self.write("connecting", &tracked)?;
        Ok(tracked)
    }

    pub(super) fn cancel_reconnect(&self) -> JsResult<J, ()> {
        let js = self.js;
        let timer = self.read("reconnectTimer")?;
        if !js.is_undefined(&timer) {
            js.clear_timer(timer)?;
        }
        self.write("reconnectTimer", &js.undefined())
    }

    fn generation_down(&self, generation: J::Value) -> JsResult<J> {
        let js = self.js;
        if !accepted(js, &self.state, &generation)? {
            return Ok(js.undefined());
        }
        self.replace_generation(js.undefined())?;
        let message = text(
            js,
            &[js.string("MCP connection '"), self.name()?, js.string("' closed")],
        )?;
        self.schedule_reconnect(js.new_instance("Error", &[message])?)
    }

    pub(super) fn schedule_reconnect(&self, error: J::Value) -> JsResult<J> {
        let js = self.js;
        let policy = self.read("policy")?;
        if js.is_undefined(&policy) {
            return Ok(js.undefined());
        }
        let pending = js.boolean(!js.is_undefined(&self.read("reconnectTimer")?));
        let now = if js.truthy(&js.call(&policy, "reconnectNeedsTime", from_ref(&pending))?) {
            js.call(&js.global_value("Date")?, "now", &[])?
        } else {
            js.number(f64::NAN)
        };
        let delay = js.call(&policy, "planReconnect", &[pending, now])?;
        let code = js.numeric(&delay).unwrap_or(ReconnectPlan::Ignore.code());
        if code == ReconnectPlan::Ignore.code() {
            return Ok(js.undefined());
        }
        if code == ReconnectPlan::Disabled.code() {
            return self.publish([js.string("failed"), self.attempts()?, error, js.undefined()]);
        }
        if code == ReconnectPlan::Exhausted.code() {
            self.clear_tools()?;
            let attempts = js.get(&self.read("reconnect")?, "maxAttempts")?;
            return self.publish([js.string("failed"), attempts, error, js.undefined()]);
        }
        self.publish([js.string("reconnecting"), self.attempts()?, error, js.undefined()])?;
        let notify = self.with_callback(|client, _| {
            let js = client.js;
            client.write("reconnectTimer", &js.undefined())?;
            let pending = client.public_call("connect")?;
            js.call(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
            Ok(js.undefined())
        })?;
        let timer = js.timer(code, &notify)?;
        self.write("reconnectTimer", &timer)?;
        js.opt_call(&timer, "unref", &[])?;
        Ok(js.undefined())
    }

    pub(super) fn clear_tools(&self) -> JsResult<J> {
        self.method("clearTools", from_ref(&self.host))
    }

    pub(super) fn publish(&self, [status, attempt, error, details]: [J::Value; 4]) -> JsResult<J> {
        let js = self.js;
        let next = js.record(&[
            ("status", status),
            ("serverName", self.name()?),
            ("attempt", attempt),
            ("catalogRevision", self.host_field("catalogRevision")?),
        ])?;
        if !js.is_undefined(&error) {
            js.define(&next, "error", &error)?;
            let code = self.method("integrationErrorCode", &[error])?;
            let support = self.method(
                "mcpSupportError",
                &[code, js.string("mcp-client"), js.string("MCP client operation failed")],
            )?;
            js.define(&next, "supportError", &support)?;
        }
        for key in ["authorization", "protocol"] {
            if !js.is_undefined(&js.opt_get(&details, key)?) {
                js.define(&next, key, &freeze(js, js.get(&details, key)?)?)?;
            }
        }
        let next = freeze(js, next)?;
        js.set(&self.host, "currentState", &next)?;
        let _ = js.opt_call(&self.host_field("options")?, "onStateChange", &[next]);
        Ok(js.undefined())
    }

    pub(super) fn not_connected(&self) -> JsResult<J> {
        let js = self.js;
        let message = text(
            js,
            &[js.string("MCP server '"), self.name()?, js.string("' is not connected")],
        )?;
        js.new_instance("Error", &[message])
    }
}

fn accepted<J: Js>(js: J, state: &J::Value, generation: &J::Value) -> JsResult<J, bool> {
    let policy = js.get_static(state, "policy")?;
    if js.is_undefined(&policy) {
        return Ok(false);
    }
    let token = js.call(&js.get_static(state, "generations")?, "get", from_ref(generation))?;
    let token = default(js, token, || Ok(js.number(0.0)))?;
    Ok(js.truthy(&js.call(&policy, "acceptsGeneration", &[token])?))
}
