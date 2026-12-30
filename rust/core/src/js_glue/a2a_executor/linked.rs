mod c1s_scope;
mod discovery;
mod redirect;
mod rpc_transport;
mod send;
mod surface;
mod surface_client;
mod surface_server;
mod surface_stream;
mod unary;

use super::{Js, JsResult, callback_with, from_ref, invoke, now, policy, text};
use crate::a2a::contexts::Contexts;
use crate::js_glue::promise::promise;
use std::{cell::RefCell, rc::Rc};

pub fn a2a_link_bridge<J: Js>(js: J, action: &str, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let first = js.get(&args, "0")?;
    match action {
        "c1sScope" => c1s_scope::dispatch(js, first, &args),
        "create" => discovery::create(js, hooks, first),
        "link" => discovery::link(js, hooks, first, js.get(&args, "1")?),
        "rpcTransport" => rpc_transport::install(js, first, &args, hooks),
        "fetchEndpoint" => redirect::open(js, first, &args, hooks),
        "surface" => surface::dispatch(js, &args, &hooks),
        _ => {
            let mut instances = js.get(&hooks, "instances")?;
            if js.is_undefined(&instances) {
                instances = js.new_instance("WeakMap", &[])?;
                js.set(&hooks, "instances", &instances)?;
            }
            if action == "init" {
                let state = initialize(js, &first, &args, hooks)?;
                // Bind JS references on the host. Only the portable context
                // table is retained by the Rust closure.
                let table = Rc::new(RefCell::new(Contexts::default()));
                let contexts = Rc::clone(&table);
                let send =
                    js.function(move |[state, input, _]| Link::new(js, &state, Rc::clone(&contexts))?.send(input))?;
                let send = js.bind_private(&send, &[js.undefined(), state.clone()])?;
                let send = unary::prepare(js, &state, table, send)?;
                js.call(&instances, "set", &[first, send])?;
                return Ok(js.undefined());
            }
            let send = js.call(&instances, "get", &[first])?;
            js.invoke(&send, &js.undefined(), &[js.get(&args, "1")?])
        }
    }
}

struct Link<J: Js> {
    js: J,
    limits: J::Value,
    hooks: J::Value,
    instance: J::Value,
    options: J::Value,
    contexts: Rc<RefCell<Contexts>>,
}

impl<J: Js> Link<J> {
    fn new(js: J, state: &J::Value, contexts: Rc<RefCell<Contexts>>) -> JsResult<J, Self> {
        Ok(Self {
            js,
            limits: js.get(state, "limits")?,
            hooks: js.get(state, "hooks")?,
            instance: js.get(state, "instance")?,
            options: js.get(state, "options")?,
            contexts,
        })
    }

    fn field(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.instance, key)
    }

    fn option(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.options, key)
    }

    fn limit(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.limits, key)
    }

    fn helper(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        invoke(self.js, &self.hooks, key, args)
    }
}

fn initialize<J: Js>(js: J, instance: &J::Value, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let client = js.get(args, "1")?;
    js.set(instance, "client", &client)?;
    let options = js.get(args, "2")?;
    let captured = invoke(js, &hooks, "snapshotLinkOptions", from_ref(&options))?;
    let card = js.get(args, "3")?;
    let owned_card = if js.is_undefined(&card) {
        js.undefined()
    } else {
        invoke(js, &hooks, "detachedFrozen", from_ref(&card))?
    };
    js.set(instance, "agentCard", &owned_card)?;
    let supplied = |id| (!js.nullish(&id)).then_some(id);
    let id = crate::a2a::links::linked_id(
        supplied(js.get(&options, "agentId")?),
        || js.opt_get(&card, "name").map(supplied),
        || js.get(&options, "baseUrl"),
    )?;
    let id = invoke(js, &hooks, "nonEmpty", &[id, js.string("A2A linked agent id")])?;
    js.set(instance, "agentId", &id)?;
    let limits = js.object()?;
    for (key, fallback) in [
        ("timeoutMs", f64::from(crate::a2a::links::DEADLINE)),
        ("teardownTimeoutMs", f64::from(crate::a2a::links::TEARDOWN)),
        ("maxRequestBytes", f64::from(crate::a2a::peer::MESSAGE_BYTES)),
        ("maxResponseBytes", f64::from(crate::a2a::peer::MESSAGE_BYTES)),
        ("maxTransportBytes", f64::from(crate::a2a::peer::WIRE_BYTES)),
        ("maxStreamEvents", f64::from(crate::a2a::links::EVENTS)),
        ("maxStreamBytes", f64::from(crate::a2a::links::STREAM_BYTES)),
        ("maxContexts", f64::from(crate::a2a::peer::CONTEXTS)),
        ("contextTtlMs", f64::from(crate::a2a::peer::CONTEXT_TTL)),
    ] {
        let value = checked_limit(js, &hooks, &options, (key, fallback))?;
        js.set(&limits, key, &value)?;
    }
    if !js.is_undefined(&js.get(&options, "historyLength")?) {
        invoke(
            js,
            &hooks,
            "positiveInteger",
            &[js.get(&options, "historyLength")?, js.string("historyLength")],
        )?;
    }
    js.record(&[
        ("instance", instance.clone()),
        ("options", captured),
        ("hooks", hooks),
        ("limits", limits),
    ])
}

fn checked_limit<J: Js>(js: J, hooks: &J::Value, options: &J::Value, (key, fallback): (&str, f64)) -> JsResult<J> {
    invoke(
        js,
        hooks,
        "defaultLimit",
        &[js.get(options, key)?, js.number(fallback), js.string(key)],
    )
}

fn start_operation<J: Js>(
    js: J,
    hooks: &J::Value,
    logger: J::Value,
    action: &str,
) -> JsResult<J, Option<[J::Value; 2]>> {
    // The integration handles are private and deliver exclusively to the
    // supplied logger. No caller can observe their ids when no sink exists.
    if js.is_undefined(&logger) {
        return Ok(None);
    }
    let operation = invoke(
        js,
        hooks,
        "beginA2AIntegrationOperation",
        &[logger, js.string("a2a-client-link"), js.string(action)],
    )?;
    let attempt = js.call(&operation, "attempt", &[js.number(1.0)])?;
    Ok(Some([attempt, operation]))
}

fn succeeded<J: Js>(js: J, handles: &Option<[J::Value; 2]>, status: &str) -> JsResult<J> {
    let Some([attempt, operation]) = handles else {
        return Ok(js.undefined());
    };
    js.call(attempt, status, &[])?;
    js.call(operation, status, &[])
}

fn failed<J: Js>(js: J, hooks: &J::Value, handles: &Option<[J::Value; 2]>, error: &J::Value) -> JsResult<J> {
    let Some([attempt, operation]) = handles else {
        return Ok(js.undefined());
    };
    let code = invoke(js, hooks, "a2aErrorCode", from_ref(error))?;
    js.call(attempt, "fail", from_ref(&code))?;
    js.call(operation, "fail", &[code])
}
