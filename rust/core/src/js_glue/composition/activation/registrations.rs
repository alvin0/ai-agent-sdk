use super::{Activation, freeze, from_host, policy, scalar, to_host};
use crate::js_glue::{Js, JsResult, callback::bind_callback};
use serde_json::{Value, json};

impl<J: Js> Activation<J> {
    pub(super) fn register_routes(&self, input: &J::Value, register: J::Value) -> JsResult<J> {
        let js = self.js;
        let routes = self.routes(input, None, true)?;
        let handle = js.invoke(&register, &js.undefined(), std::slice::from_ref(&routes))?;
        let row = js.record(&[("active", js.boolean(true)), ("routes", routes), ("handle", handle)])?;
        js.call(&self.get("registrations")?, "push", std::slice::from_ref(&row))?;
        let context = js.record(&[("state", self.state.clone()), ("row", row)])?;
        let release = bind_callback(js, &context, move |[ctx, _, _]| {
            let host = Self {
                js,
                state: js.get(&ctx, "state")?,
            };
            host.check_disposal()?;
            let row = js.get(&ctx, "row")?;
            if js.truthy(&js.get(&row, "active")?) {
                js.call(&row, "handle", &[])?;
                js.set(&row, "active", &js.boolean(false))?;
            }
            Ok(js.undefined())
        })?;
        let replace = bind_callback(js, &context, move |[ctx, next, _]| {
            let host = Self {
                js,
                state: js.get(&ctx, "state")?,
            };
            let row = js.get(&ctx, "row")?;
            if !js.truthy(&js.get(&row, "active")?) {
                return host.fail("lifecycleError");
            }
            let routes = host.routes(&next, Some(&row), host.embedding()?)?;
            js.call(&js.get(&row, "handle")?, "replace", std::slice::from_ref(&routes))?;
            js.set(&row, "routes", &routes)?;
            Ok(js.undefined())
        })?;
        js.set(&release, "replace", &replace)?;
        freeze(js, release)
    }

    pub(super) fn use_middleware(&self, register: J::Value) -> JsResult<J> {
        let js = self.js;
        self.check_setup()?;
        let release = js.invoke(&register, &js.undefined(), &[])?;
        let context = js.record(&[("state", self.state.clone()), ("release", release)])?;
        bind_callback(js, &context, move |[ctx, _, _]| {
            let host = Self {
                js,
                state: js.get(&ctx, "state")?,
            };
            host.check_disposal()?;
            if !js.truthy(&js.get(&ctx, "released")?) {
                js.set(&ctx, "released", &js.boolean(true))?;
                js.invoke(&js.get(&ctx, "release")?, &js.undefined(), &[])?;
            }
            Ok(js.undefined())
        })
    }

    fn check_setup(&self) -> JsResult<J> {
        let js = self.js;
        if !js.equal(&self.phase("canSetup")?, &js.boolean(true)) {
            return self.fail("lifecycleError");
        }
        self.check_abort(&self.options("signal")?)
    }

    fn check_disposal(&self) -> JsResult<J, ()> {
        let js = self.js;
        if js.equal(&self.phase("canDispose")?, &js.boolean(false)) {
            return self.fail("lifecycleError");
        }
        Ok(())
    }

    fn routes(&self, input: &J::Value, except: Option<&J::Value>, nonempty: bool) -> JsResult<J> {
        self.check_setup()?;
        let js = self.js;
        let occupied = if self.embedding()? {
            json!([])
        } else {
            self.active_routes(except)?
        };
        let facts = json!({"allowed": self.allowed()?, "occupied": occupied, "nonempty": nonempty});
        let routes = policy(js, "claims", facts, |effect, payload| {
            if effect != "routes" {
                return self.fail("claimError");
            }
            let values = js.invoke(
                &self.hook("arrayData")?,
                &js.undefined(),
                &[input.clone(), to_host(js, &payload)?],
            )?;
            let data = js
                .elements(&values)?
                .into_iter()
                .map(|value| scalar(js, value))
                .collect::<JsResult<J, Vec<_>>>()?;
            Ok(Value::Array(data))
        })?;
        freeze(js, to_host(js, &routes)?)
    }

    pub(super) fn active_routes(&self, except: Option<&J::Value>) -> JsResult<J, Value> {
        let js = self.js;
        let mut routes = Vec::new();
        for row in js.elements(&self.get("registrations")?)? {
            if !js.truthy(&js.get(&row, "active")?) || except.is_some_and(|except| js.equal(&row, except)) {
                continue;
            }
            for route in js.elements(&js.get(&row, "routes")?)? {
                routes.push(from_host(js, route)?);
            }
        }
        Ok(Value::Array(routes))
    }

    pub(super) fn has_active(&self) -> JsResult<J, bool> {
        let js = self.js;
        for row in js.elements(&self.get("registrations")?)? {
            if js.truthy(&js.get(&row, "active")?) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn indexed(&self, array: &J::Value, index: &Value) -> JsResult<J> {
        self.js.get(array, &index.to_string())
    }
}
