//! Live managed-team operations. The managed entry owns the host capabilities,
//! while the weak map owns each team's state and its exposed action functions.
use super::{Js, JsResult};
mod close;
mod control;
mod lifetime;
mod mail;
pub(super) mod peers;
pub(super) mod ports;
mod roster;
pub(super) mod setup;
mod spawn;
mod start;
mod wait;
mod workers;
use crate::js_glue::promise::{Scope, promise};
use std::slice::from_ref;

#[derive(Clone)]
struct Team<J: Js> {
    js: J,
    host: J::Value,
}

pub(in crate::js_glue) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    js.variadic(&js.get(args, "0")?, |js, host, args| {
        js.prefer_named_properties();
        let [op, owner, rest @ ..] = args else {
            return Err(js.error("TypeError", "Missing managed team arguments"));
        };
        let team = Team { js, host };
        if js.equal(op, &js.string("init")) {
            return team.init(owner, rest.first().cloned().unwrap_or_else(|| js.undefined()));
        }
        team.execute(owner, op, rest)
    })
}

impl<J: Js> Team<J> {
    fn host(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js
            .invoke(&self.js.get(&self.host, key)?, &self.js.undefined(), args)
    }
    fn map(&self, name: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.js.get(&self.host, name)?, method, args)
    }
    fn init(&self, owner: &J::Value, source: J::Value) -> JsResult<J> {
        let js = self.js;
        let runtime = self.host("requireRustRuntime", &[])?;
        let captured = self.host("captureManaged", std::slice::from_ref(&source))?;
        let options = js.get(&captured, "options")?;
        let team = js.opt_get(&options, "team")?;
        let constructor = js.get(&self.host, "AgentTeam")?;
        let shared = js.is_instance(&team, &constructor)?;
        let (surface, previous, delivery) = if shared {
            let arg = std::slice::from_ref(&team);
            let previous = self.map("ownedActions", "get", arg)?;
            let cached = self.map("reusable", "get", arg)?;
            let delivery = if js.nullish(&cached) {
                self.receiver_options(&team)?
            } else {
                cached
            };
            (team, previous, delivery)
        } else {
            (
                js.undefined(),
                js.undefined(),
                self.host("teamDeliveryConfig", &[team])?,
            )
        };
        let plan = self.host(
            "openManaged",
            &[
                options,
                delivery.clone(),
                surface.clone(),
                previous.clone(),
                js.get(&constructor, "prototype")?,
                js.boolean(!js.is_undefined(&js.get(&runtime, "TeamSessionEngine")?)),
            ],
        )?;
        let live = Live {
            team: self.clone(),
            state: self.host("handles", &[plan, surface.clone(), previous, delivery])?,
        };
        let state = live.initialize(owner, source, (&captured, js.get(&runtime, "TeamSessionEngine")?))?;
        self.map("managed", "set", &[owner.clone(), state])?;
        if shared {
            self.map("reusable", "delete", &[surface])?;
        }
        Ok(js.undefined())
    }
    fn invalid(&self, reason: &str) -> JsResult<J> {
        let js = self.js;
        let labels = js.get(&self.host("queueBindings", &[])?, "facade")?;
        Err(js.error("TypeError", &js.text(&js.get(&labels, reason)?).unwrap_or_default()))
    }
    fn execute(&self, owner: &J::Value, op: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let state = self.map("managed", "get", std::slice::from_ref(owner))?;
        if js.is_undefined(&state) {
            return self.invalid("invalid");
        }
        let Some(name) = js.text(op) else {
            return self.invalid("command");
        };
        if matches!(name.as_str(), "spawn" | "awaitWorker") {
            let live = Live {
                team: self.clone(),
                state: js.get(&state, "live")?,
            };
            let result = if name == "spawn" {
                live.spawn(args)
            } else {
                live.await_worker(args)
            };
            return result.or_else(|error| js.adopt_result(|| Err(error)));
        }
        if name == "live"
            || !js.truthy(&js.call(&js.global_value("Object")?, "hasOwn", &[state.clone(), op.clone()])?)
        {
            return self.invalid("command");
        }
        js.invoke(&js.get(&state, &name)?, &js.undefined(), args)
    }
}

#[derive(Clone)]
struct Live<J: Js> {
    team: Team<J>,
    state: J::Value,
}

impl<J: Js> Live<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.team.js.get(&self.state, key)
    }
    fn call(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.team.js.invoke(&self.get(key)?, &self.team.js.undefined(), args)
    }
    fn method(&self, key: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.team.js.call(&self.get(key)?, method, args)
    }
    fn arg(&self, args: &[J::Value], n: usize) -> J::Value {
        args.get(n).cloned().unwrap_or_else(|| self.team.js.undefined())
    }
    fn bind(&self, slots: &[J::Value], f: fn(&Self, &[J::Value]) -> JsResult<J>) -> JsResult<J> {
        let mut handles = vec![self.state.clone()];
        handles.extend_from_slice(slots);
        self.team
            .js
            .bind_slots(&self.team.host, &handles, move |js, host, args| {
                js.prefer_named_properties();
                let [state, rest @ ..] = args else {
                    return Err(js.error("TypeError", "Missing managed callback state"));
                };
                let live = Self {
                    team: Team { js, host },
                    state: state.clone(),
                };
                f(&live, rest)
            })
    }
}

impl<J: Js> Live<J> {
    fn host(&self, k: &str, args: &[J::Value]) -> JsResult<J> {
        self.team.host(k, args)
    }
    fn put(&self, k: &str, v: J::Value) -> JsResult<J, ()> {
        self.team.js.set(&self.state, k, &v)
    }
    fn field(&self, k: &str, n: &str) -> JsResult<J> {
        self.team.js.get(&self.get(k)?, n)
    }
    fn plan(&self, n: &str) -> JsResult<J> {
        self.field("binding", n)
    }
    fn flag(&self, n: &str) -> JsResult<J, bool> {
        Ok(self.team.js.truthy(&self.plan(n)?))
    }
    fn terminal(&self) -> JsResult<J, bool> {
        Ok(!self.team.js.is_undefined(&self.get("terminal")?))
    }
    fn empty(&self) -> JsResult<J> {
        Ok(self.team.js.undefined())
    }
    fn failure(&self, key: &str) -> JsResult<J> {
        let js = self.team.js;
        Err(js.throw(js.new_instance("Error", &[self.field("labels", key)?])?))
    }
    fn policy(&self, op: &str, data: J::Value) -> JsResult<J> {
        self.host("agentPolicy", &[self.team.js.string(op), data])
    }
    fn lookup(&self, name: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        if !self.terminal()? {
            let worker = self.method("team", "workerAt", from_ref(name))?;
            if !js.equal(&worker, &js.null()) {
                return Ok(worker);
            }
        }
        self.policy("teamPortFacadeError", js.array(&[js.string("worker"), name.clone()])?)
    }
    fn slot(&self, id: &J::Value) -> JsResult<J> {
        self.method("capabilities", "get", from_ref(id))
    }
    fn pending(&self, id: &J::Value) -> JsResult<J> {
        self.call("pendingFor", from_ref(id))
    }
    fn task<F, Fut>(&self, run: F) -> JsResult<J>
    where
        F: FnOnce(Self, Scope<J>) -> Fut,
        Fut: Future<Output = JsResult<J>> + 'static,
    {
        let own = self.clone();
        promise(self.team.js, move |scope| run(own, scope))
    }
    fn ignore(&self, pending: &J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        js.call(pending, "catch", &[self.get("ignore")?])?;
        Ok(())
    }
    fn frozen(&self, v: J::Value) -> JsResult<J> {
        self.host("freezePacket", &[v])
    }
    fn stopped(&self) -> JsResult<J> {
        self.get("closedSignal")
    }
    fn check(&self, signal: &J::Value) -> JsResult<J> {
        if self.team.js.nullish(signal) {
            self.empty()
        } else {
            // int32y run-managed-team.ts:295,444,462,549
            self.team
                .js
                .call_labeled(signal, ("throwIfAborted", "signal?.throwIfAborted"), &[])
        }
    }
    fn member(&self, name: &J::Value) -> JsResult<J> {
        self.team.js.get(&self.lookup(name)?, "member")
    }
    fn lead(&self, name: &J::Value) -> JsResult<J, bool> {
        Ok(self.team.js.equal(name, &self.get("leadName")?))
    }
}
