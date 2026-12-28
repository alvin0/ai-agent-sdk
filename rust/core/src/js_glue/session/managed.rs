//! Live managed-team operations. The managed entry owns the host capabilities,
//! while the weak map owns each team's state and its exposed action functions.
use super::{Js, JsResult};
use crate::js_glue::Type;
mod caller;
mod close;
mod configuration;
mod control;
mod control_wait;
mod effects;
mod lifetime;
mod mail;
mod members;
pub(super) mod peers;
pub(super) mod ports;
mod progress;
mod public;
mod roster;
pub(super) mod setup;
mod spawn;
mod start;
mod wait;
mod wakes;
mod workers;
use crate::js_glue::promise::Channel;
use crate::js_glue::promise::{Scope, promise};
use std::rc::Rc;
use std::slice::from_ref;

#[derive(Clone)]
struct Team<J: Js> {
    js: J,
    host: J::Value,
    completions: Option<Rc<Channel<J>>>,
}

pub(in crate::js_glue) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let host = js.get_static(args, "0")?;
    let completions = Channel::new(js, js.get_static(&host, "awaitProviderEffect")?)?;
    js.variadic(&host, move |js, host, args| {
        let [op, owner, rest @ ..] = args else {
            return Err(js.error("TypeError", "Missing managed team arguments"));
        };
        let team = Team {
            js,
            host,
            completions: completions.clone(),
        };
        if js.equal(op, &js.string("waits")) {
            return Live {
                team,
                state: owner.clone(),
            }
            .control_waits();
        }
        if js.equal(op, &js.string("init")) {
            return team.init(owner, rest.first().cloned().unwrap_or_else(|| js.undefined()));
        }
        team.execute(owner, op, rest)
    })
}

impl<J: Js> Team<J> {
    fn host(&self, key: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js
            .invoke(&self.js.get_static(&self.host, key)?, &self.js.undefined(), args)
    }
    fn map(&self, name: &'static str, method: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js
            .call_static(&self.js.get_static(&self.host, name)?, method, args)
    }
    fn init(&self, owner: &J::Value, source: J::Value) -> JsResult<J> {
        let js = self.js;
        let runtime = self.host("requireRustRuntime", &[])?;
        let captured = self.host("captureManaged", std::slice::from_ref(&source))?;
        let options = js.get_static(&captured, "options")?;
        let team = js.opt_get_static(&options, "team")?;
        let constructor = js.get_static(&self.host, "AgentTeam")?;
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
            // A team of its own takes only the own fields of these options.
            let own = if js.type_of(&team) == Type::Object {
                let copy = js.object()?;
                js.spread(&copy, team)?;
                copy
            } else {
                team
            };
            (js.undefined(), js.undefined(), self.host("teamDeliveryConfig", &[own])?)
        };
        let plan = self.host(
            "openManaged",
            &[
                options,
                delivery.clone(),
                surface.clone(),
                previous.clone(),
                js.get_static(&constructor, "prototype")?,
                js.boolean(!js.is_undefined(&js.get_static(&runtime, "TeamSessionEngine")?)),
            ],
        )?;
        let live = Live {
            team: self.clone(),
            state: self.open_state(plan, [surface.clone(), previous, delivery])?,
        };
        let state = live.initialize(
            owner,
            source,
            (&captured, js.get_static(&runtime, "TeamSessionEngine")?),
        )?;
        self.map("managed", "set", &[owner.clone(), state])?;
        if shared {
            self.map("reusable", "delete", &[surface])?;
        }
        Ok(js.undefined())
    }
    fn invalid(&self, reason: &str) -> JsResult<J> {
        let js = self.js;
        let labels = js.get_static(&self.host("queueBindings", &[])?, "facade")?;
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
                state: js.get_static(&state, "live")?,
            };
            let result = if name == "spawn" {
                live.spawn(args)
            } else {
                live.await_worker(args)
            };
            return result.or_else(|error| js.adopt_result(|| Err(error)));
        }
        if name == "live"
            || !js.truthy(&js.call_static(&js.global_value("Object")?, "hasOwn", &[state.clone(), op.clone()])?)
        {
            return self.invalid("command");
        }
        js.invoke(&js.get(&state, &name)?, &js.undefined(), args)
    }
}

type Method<J> = (&'static str, fn(&Live<J>, &[<J as Js>::Value]) -> JsResult<J>);

#[derive(Clone)]
struct Live<J: Js> {
    team: Team<J>,
    state: J::Value,
}

impl<J: Js> Live<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.team.js.get_static(&self.state, key)
    }
    fn call(&self, key: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.team.js.invoke(&self.get(key)?, &self.team.js.undefined(), args)
    }
    fn method(&self, key: &'static str, method: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.team.js.call_static(&self.get(key)?, method, args)
    }
    fn arg(&self, args: &[J::Value], n: usize) -> J::Value {
        args.get(n).cloned().unwrap_or_else(|| self.team.js.undefined())
    }
    // The JS host owns one unbound callback per operation. Only the state
    // argument varies across teams. Keep it on the bound JS function so a
    // team can be collected independently of the callback cache.
    fn callbacks(&self, key: &'static str, methods: &[Method<J>]) -> JsResult<J> {
        let js = self.team.js;
        let cache = js.get_static(&self.team.host, "callbacks")?;
        let mut group = js.get_static(&cache, key)?;
        if js.is_undefined(&group) {
            let mut fields = Vec::with_capacity(methods.len());
            for &(name, f) in methods {
                let entry = self.bind_handles(&[], f)?;
                fields.push((name, entry));
            }
            group = js.record_static(&fields)?;
            js.set_static(&cache, key, &group)?;
        }
        self.host("bindCallbacks", &[group, self.state.clone()])
    }
    fn bind(&self, slots: &[J::Value], f: fn(&Self, &[J::Value]) -> JsResult<J>) -> JsResult<J> {
        let mut handles = vec![self.state.clone()];
        handles.extend_from_slice(slots);
        self.bind_handles(&handles, f)
    }
    fn bind_handles(&self, handles: &[J::Value], f: fn(&Self, &[J::Value]) -> JsResult<J>) -> JsResult<J> {
        let completions = self.team.completions.clone();
        self.team
            .js
            .bind_slots(&self.team.host, handles, move |js, host, args| {
                let [state, rest @ ..] = args else {
                    return Err(js.error("TypeError", "Missing managed callback state"));
                };
                let live = Self {
                    team: Team {
                        js,
                        host,
                        completions: completions.clone(),
                    },
                    state: state.clone(),
                };
                f(&live, rest)
            })
    }
}

impl<J: Js> Live<J> {
    fn host(&self, k: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.team.host(k, args)
    }
    /// Whether the lead has a run, as a value of the host.
    fn lead_run(&self) -> JsResult<J> {
        self.host("hasRun", &[self.get("lead")?])
    }
    fn lead_runs(&self) -> JsResult<J, bool> {
        Ok(self.team.js.truthy(&self.lead_run()?))
    }
    fn put(&self, k: &'static str, v: J::Value) -> JsResult<J, ()> {
        self.team.js.set_static(&self.state, k, &v)
    }
    fn field(&self, k: &'static str, n: &'static str) -> JsResult<J> {
        self.team.js.get_static(&self.get(k)?, n)
    }
    fn plan(&self, n: &'static str) -> JsResult<J> {
        self.field("binding", n)
    }
    fn flag(&self, n: &'static str) -> JsResult<J, bool> {
        Ok(self.team.js.truthy(&self.plan(n)?))
    }
    fn terminal(&self) -> JsResult<J, bool> {
        Ok(!self.team.js.is_undefined(&self.get("terminal")?))
    }
    fn empty(&self) -> JsResult<J> {
        Ok(self.team.js.undefined())
    }
    fn failure(&self, key: &'static str) -> JsResult<J> {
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
        js.call_static(pending, "catch", &[self.get("ignore")?])?;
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
        self.team.js.get_static(&self.lookup(name)?, "member")
    }
    fn lead(&self, name: &J::Value) -> JsResult<J, bool> {
        Ok(self.team.js.equal(name, &self.get("leadName")?))
    }
}
