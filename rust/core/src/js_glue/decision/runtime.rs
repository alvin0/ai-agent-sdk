mod evaluate;

use super::{Decision, Js, JsResult, NO_DEADLINE, Type, argument, nullish, promise};

impl<J: Js> Decision<J> {
    pub(super) fn runtime(&self, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let policy = self.hook(
            "resolveRetryPolicy",
            &[js.get(&options, "retryPolicy")?, js.string("decision.retryPolicy")],
        )?;
        let timeout = nullish(js, js.get(&options, "timeoutMs")?, || js.number(NO_DEADLINE));
        let context = js.get(&options, "context")?;
        self.timeout("decision", timeout.clone(), true)?;
        let state = js.record(&[
            ("policy", policy),
            ("timeout", timeout),
            ("context", context),
            ("routes", js.new_instance("Map", &[])?),
            ("cleanups", js.array(&[])?),
            ("root", js.new_instance("AbortController", &[])?),
            ("closed", js.boolean(false)),
        ])?;
        let runtime = js.record(&[
            (
                "registerAdapter",
                self.method(&state, |driver, state, args| {
                    let js = driver.js;
                    driver.register(&state, argument(js, args, 0), argument(js, args, 1))
                })?,
            ),
            (
                "decisionModel",
                self.method(&state, |driver, state, args| {
                    driver.decision_model(state, argument(driver.js, args, 0))
                })?,
            ),
            (
                "close",
                self.method(&state, |driver, state, _| {
                    promise(driver.js, |_| async move { driver.close_runtime(&state, false) })
                })?,
            ),
        ])?;
        if let Err(error) = self.install_plugins(&state, js.get(&options, "providers")?, &runtime) {
            let _ = self.close_runtime(&state, true);
            return Err(error);
        }
        self.freeze(runtime)
    }

    fn assert_open(&self, state: &J::Value) -> JsResult<J, ()> {
        if self.js.truthy(&self.js.get(state, "closed")?) {
            return Err(self.error("Decision runtime is closed", "DECISION_RUNTIME_CLOSED"));
        }
        Ok(())
    }

    fn register(&self, state: &J::Value, selected: J::Value, adapter: J::Value) -> JsResult<J> {
        let js = self.js;
        self.assert_open(state)?;
        if js.type_of(&js.opt_get(&adapter, "evaluate")?) != Type::Function
            || js.type_of(&js.opt_get(&adapter, "prepareDecisionCall")?) != Type::Function
        {
            return Err(js.error("Error", "Invalid decision registration"));
        }
        let routes = js.get(state, "routes")?;
        self.policy(
            "routes",
            js.record(&[
                ("routes", selected.clone()),
                ("registered", array_from(js, js.call(&routes, "keys", &[])?)?),
                ("message", js.string("Invalid decision registration")),
            ])?,
        )?;
        let mut entries = Vec::new();
        for route in js.elements(&array_from(js, selected)?)? {
            let candidate = js.call(&adapter, "providerRetryPolicy", std::slice::from_ref(&route))?;
            let policy = if js.nullish(&candidate) {
                js.get(state, "policy")?
            } else {
                candidate
            };
            let retry = self.route_policy(&policy)?;
            let entry = self.freeze(js.record(&[("adapter", adapter.clone()), ("retryPolicy", retry)])?)?;
            entries.push((route, entry));
        }
        for (route, entry) in &entries {
            js.call(&routes, "set", &[route.clone(), entry.clone()])?;
        }

        // Store the captured registration in JS so an adapter can refer back to its own handle.
        let entries = entries
            .into_iter()
            .map(|(route, entry)| js.array(&[route, entry]))
            .collect::<JsResult<J, Vec<_>>>()?;
        let data = js.record(&[("routes", routes), ("entries", js.array(&entries)?)])?;
        let dispose = self.method(&data, |driver, data, _| driver.dispose_routes(&data))?;
        self.freeze(js.record(&[("dispose", dispose)])?)
    }

    fn dispose_routes(&self, data: &J::Value) -> JsResult<J> {
        let js = self.js;
        let entries = js.get(data, "entries")?;
        if js.is_undefined(&entries) {
            return Ok(js.undefined());
        }
        js.set(data, "entries", &js.undefined())?;
        let routes = js.get(data, "routes")?;
        for entry in js.elements(&entries)? {
            let route = js.get(&entry, "0")?;
            let current = js.call(&routes, "get", std::slice::from_ref(&route))?;
            if js.equal(&current, &js.get(&entry, "1")?) {
                js.call(&routes, "delete", &[route])?;
            }
        }
        Ok(js.undefined())
    }

    fn route_policy(&self, policy: &J::Value) -> JsResult<J> {
        let js = self.js;
        let input = js.record(&[("mode", js.get(policy, "mode")?)])?;
        if js.equal(&js.get(policy, "mode")?, &js.string("normal")) {
            for key in ["maxRetries", "retryableCodes"] {
                js.define(&input, key, &js.get(policy, key)?)?;
            }
        }
        let backoff = js.record(&[
            ("initialDelayMs", js.get(policy, "initialDelayMs")?),
            ("maxDelayMs", js.get(policy, "maxDelayMs")?),
            ("jitterRatio", js.get(policy, "jitterRatio")?),
        ])?;
        js.define(&input, "backoff", &backoff)?;
        self.hook("resolveRetryPolicy", &[input, js.string("decision.route.retryPolicy")])
    }

    fn install_plugins(&self, state: &J::Value, providers: J::Value, runtime: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if js.nullish(&providers) {
            return Ok(());
        }
        let ids = js.new_instance("Set", &[])?;
        super::super::iterable::for_each(js, &providers, |plugin| {
            if !js.equal(&js.get(&plugin, "kind")?, &js.string("decision-provider-plugin"))
                || !js.equal(&js.get(&plugin, "apiVersion")?, &js.number(1.0))
                || js.truthy(&js.call(&ids, "has", &[js.get(&plugin, "id")?])?)
            {
                return Err(js.error("Error", "Incompatible or duplicate decision plugin"));
            }
            self.identifier(js.get(&plugin, "id")?, "Plugin id")?;
            js.call(&ids, "add", &[js.get(&plugin, "id")?])?;
            let claims = js.new_instance("Set", &[js.get(&plugin, "routes")?])?;
            let data = js.record(&[("claims", claims), ("runtime", runtime.clone())])?;
            let register = self.method(&data, |driver, data, args| driver.register_claims(&data, args))?;
            let registrar = self.freeze(js.record(&[("registerAdapter", register)])?)?;
            let cleanup = js.call_labeled(&plugin, ("setup", "plugin.setup"), &[registrar])?;
            match js.type_of(&cleanup) {
                Type::Undefined => {}
                Type::Function => {
                    js.call(&js.get(state, "cleanups")?, "push", &[cleanup])?;
                }
                _ => return Err(js.error("Error", "Invalid decision plugin cleanup")),
            }
            Ok(())
        })
    }

    fn register_claims(&self, data: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let routes = argument(js, args, 0);
        let claims = js.get(data, "claims")?;
        let outside =
            js.function(move |[route, _, _]| Ok(js.boolean(!js.truthy(&js.call(&claims, "has", &[route])?))))?;
        if js.truthy(&js.call(&routes, "some", &[outside])?) {
            return Err(js.error("Error", "Decision plugin registration escapes route claims"));
        }
        js.call(
            &js.get(data, "runtime")?,
            "registerAdapter",
            &[routes, argument(js, args, 1)],
        )
    }

    fn close_runtime(&self, state: &J::Value, rollback: bool) -> JsResult<J> {
        let js = self.js;
        if !rollback && js.truthy(&js.get(state, "closed")?) {
            return Ok(js.undefined());
        }
        js.set(state, "closed", &js.boolean(true))?;
        js.call(&js.get(state, "root")?, "abort", &[])?;
        js.call(&js.get(state, "routes")?, "clear", &[])?;
        let callbacks = js.call(&js.get(state, "cleanups")?, "splice", &[js.number(0.0)])?;
        let mut failures = Vec::new();
        for cleanup in js.elements(&callbacks)?.into_iter().rev() {
            if let Err(error) = js.invoke(&cleanup, &js.undefined(), &[])
                && !rollback
            {
                failures.push(js.caught(error)?);
            }
        }
        if failures.is_empty() {
            return Ok(js.undefined());
        }
        let error = js.new_instance(
            "AggregateError",
            &[js.array(&failures)?, js.string("Decision provider cleanup failed")],
        )?;
        Err(js.throw(error))
    }
}

pub(super) fn array_from<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Array")?, "from", &[value])
}
