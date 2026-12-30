mod discovery;
mod stream;

use super::{Js, JsResult};
use crate::{
    routing::{FailoverClassification, FailoverRoutes, classify_failure},
    runtime,
};
use discovery::{Operation, Query};
use std::{cell::RefCell, rc::Rc};

type Routes = Rc<RefCell<FailoverRoutes>>;

struct Failover<J: Js> {
    js: J,
    members: J::Value,
    options: J::Value,
    hooks: J::Value,
    routes: Routes,
}

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let method = js.text(&js.get(args, "0")?).unwrap_or_default();
    let input = js.get(args, "1")?;
    match method.as_str() {
        "shouldFailover" => Ok(js.boolean(default_eligible(js, &input)?)),
        "cooldown" => Ok(js.number(default_cooldown(js, &input)?)),
        "new" => create(js, input, js.get(args, "2")?, js.get(args, "3")?),
        _ => Err(js.error("TypeError", "Unknown failover operation")),
    }
}

fn create<J: Js>(js: J, members: J::Value, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let length = js.get(&members, "length")?;
    if js.equal(&length, &js.number(0.0)) {
        return Err(js.error("TypeError", "withFailover requires at least one member"));
    }
    let id = js.function(move |[member, _, _]| member_id(js, &member))?;
    let ids = js.new_instance("Set", &[js.call(&members, "map", &[id])?])?;
    if !js.equal(&js.get(&ids, "size")?, &js.get(&members, "length")?) {
        return Err(js.error("TypeError", crate::routing::DISTINCT_MEMBERS));
    }
    let values = js.call(&js.global_value("Array")?, "from", std::slice::from_ref(&members))?;
    let values = js.call(&js.global_value("Object")?, "freeze", &[values])?;
    let size = index(js, &js.get(&members, "length")?)?;
    let routes = Rc::new(RefCell::new(FailoverRoutes::new(size)));
    let adapter = js.construct(&js.get(&hooks, "FailoverAdapter")?, &[])?;
    let state = js.record(&[("members", values), ("options", options), ("hooks", hooks)])?;
    install(js, &adapter, state, routes)?;
    Ok(adapter)
}

fn install<J: Js>(js: J, adapter: &J::Value, state: J::Value, routes: Routes) -> JsResult<J, ()> {
    let info = js.function(move |[state, provider, _]| {
        let name = js.get(&js.get(&state, "options")?, "displayName")?;
        let name = if js.nullish(&name) { provider.clone() } else { name };
        js.record(&[("id", provider), ("name", name)])
    })?;
    let shared = Rc::clone(&routes);
    let list = js.function(move |[state, provider, signal]| {
        Failover::load(js, &state, &shared)?.discover(Query {
            operation: Operation::List,
            provider,
            model: js.undefined(),
            signal,
            context: js.undefined(),
        })
    })?;
    let shared = Rc::clone(&routes);
    let resolve = js.function5(move |[state, provider, model, signal, _]| {
        Failover::load(js, &state, &shared)?.discover(Query {
            operation: Operation::Resolve,
            provider,
            model,
            signal,
            context: js.undefined(),
        })
    })?;
    let shared = Rc::clone(&routes);
    let prepare = js.function5(move |[state, provider, model, signal, context]| {
        Failover::load(js, &state, &shared)?.discover(Query {
            operation: Operation::Prepare,
            provider,
            model,
            signal,
            context,
        })
    })?;
    let stream = js
        .function(move |[state, options, context]| Failover::load(js, &state, &routes)?.open(options, context, None))?;
    for (name, value) in [
        ("providerInfo", info),
        ("listModels", list),
        ("resolveModel", resolve),
        ("prepareCall", prepare),
        ("stream", stream),
    ] {
        // The adapter's callbacks retain configuration on the JavaScript heap.
        let value = js.bind_private(&value, &[js.undefined(), state.clone()])?;
        let descriptor = js.record(&[
            ("value", value),
            ("writable", js.boolean(true)),
            ("configurable", js.boolean(true)),
        ])?;
        js.call(
            &js.global_value("Object")?,
            "defineProperty",
            &[adapter.clone(), js.string(name), descriptor],
        )?;
    }
    Ok(())
}

fn default_eligible<J: Js>(js: J, failure: &J::Value) -> JsResult<J, bool> {
    let code = js.text(&js.get(failure, "code")?).unwrap_or_default();
    Ok(classify_failure(&code) != FailoverClassification::Ineligible)
}

fn default_cooldown<J: Js>(js: J, failure: &J::Value) -> JsResult<J, f64> {
    let code = js.text(&js.get(failure, "code")?).unwrap_or_default();
    let requested = if matches!(
        classify_failure(&code),
        FailoverClassification::Quota | FailoverClassification::RateLimit
    ) {
        js.numeric(&js.get(failure, "providerRetryAfterMs")?)
    } else {
        None
    };
    Ok(requested
        .filter(|value| value.is_nan())
        .unwrap_or_else(|| runtime::cooldown(&code, requested.unwrap_or(f64::NAN))))
}

fn member_id<J: Js>(js: J, member: &J::Value) -> JsResult<J> {
    let id = js.get(member, "id")?;
    if js.nullish(&id) {
        js.get(member, "provider")
    } else {
        Ok(id)
    }
}

fn index<J: Js>(js: J, value: &J::Value) -> JsResult<J, u32> {
    let number = js
        .numeric(value)
        .filter(|n| *n >= 0.0 && *n <= f64::from(u32::MAX) && n.fract() == 0.0)
        .ok_or_else(|| js.error("TypeError", "Invalid failover member index"))?;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Validated u32 range"
    )]
    Ok(number as u32)
}

impl<J: Js> Failover<J> {
    fn load(js: J, state: &J::Value, routes: &Routes) -> JsResult<J, Rc<Self>> {
        Ok(Rc::new(Self {
            js,
            members: js.get(state, "members")?,
            options: js.get(state, "options")?,
            hooks: js.get(state, "hooks")?,
            routes: Rc::clone(routes),
        }))
    }

    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&self.hooks, key)?, &js.undefined(), args)
    }

    fn member(&self, member: u32) -> JsResult<J> {
        self.js.get(&self.members, &member.to_string())
    }

    fn id(&self, member: u32) -> JsResult<J> {
        member_id(self.js, &self.member(member)?)
    }

    fn now(&self) -> JsResult<J, f64> {
        let js = self.js;
        let clock = js.get(&self.options, "now")?;
        let read = if js.nullish(&clock) {
            self.hook("systemMonotonicNow", &[])?
        } else {
            js.invoke(&clock, &js.undefined(), &[])?
        };
        Ok(js.numeric(&read).unwrap_or(f64::NAN))
    }

    fn order(&self) -> JsResult<J, Vec<u32>> {
        let now = self.now()?;
        Ok(self.routes.borrow().order(now))
    }

    fn eligible(&self, failure: &J::Value) -> bool {
        let js = self.js;
        let result = (|| {
            let callback = js.get(&self.options, "shouldFailover")?;
            if js.nullish(&callback) {
                default_eligible(js, failure)
            } else {
                let result = js.invoke(&callback, &js.undefined(), std::slice::from_ref(failure))?;
                Ok(js.truthy(&result))
            }
        })();
        crate::routing::eligibility(result)
    }

    fn trip(&self, change: Switch<J>) -> JsResult<J, ()> {
        let member = change.member;
        crate::routing::transition(
            self.cooldown(&change.failure),
            || self.now(),
            |now, delay| self.routes.borrow_mut().trip(member, now, delay),
            |delay| {
                let _ = self.publish_trip(change, delay);
            },
        )
    }

    fn cooldown(&self, failure: &J::Value) -> JsResult<J, f64> {
        let js = self.js;
        let callback = js.get(&self.options, "cooldownMs")?;
        if js.nullish(&callback) {
            default_cooldown(js, failure)
        } else {
            let result = js.invoke(&callback, &js.undefined(), std::slice::from_ref(failure))?;
            Ok(js.numeric(&result).unwrap_or_default())
        }
    }

    fn publish_trip(&self, change: Switch<J>, delay: f64) -> JsResult<J> {
        let Switch {
            provider,
            member,
            failure,
            next,
        } = change;
        let js = self.js;
        let callback = js.get(&self.options, "onFailover")?;
        if js.nullish(&callback) {
            return Ok(js.undefined());
        }
        let event = js.record(&[
            ("provider", provider),
            ("from", self.id(member)?),
            ("to", next.map_or_else(|| Ok(js.undefined()), |next| self.id(next))?),
            ("failure", failure),
            ("cooldownMs", js.number(delay)),
        ])?;
        js.invoke(&callback, &self.options, &[event])
    }
}

struct Switch<J: Js> {
    provider: J::Value,
    member: u32,
    failure: J::Value,
    next: Option<u32>,
}
