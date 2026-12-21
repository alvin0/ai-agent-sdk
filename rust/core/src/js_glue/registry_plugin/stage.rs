use super::{Js, JsResult, Plugin, Type};

impl<J: Js> Plugin<J> {
    pub(super) fn stage(&self, owner: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = js.record(&[
            ("id", self.id.clone()),
            ("host", self.host.clone()),
            ("hooks", self.hooks.clone()),
            ("owner", owner),
            ("staging", js.boolean(true)),
            ("adapters", js.array(&[])?),
            ("middleware", js.array(&[])?),
        ])?;
        let register = js.function(move |[state, routes, adapter]| {
            let plugin = Self::from_stage(js, &state)?;
            plugin.register(&state, routes, adapter)
        })?;
        let middleware = js.function(move |[state, callback, _]| {
            let plugin = Self::from_stage(js, &state)?;
            plugin.middleware(&state, callback)
        })?;
        let registrar = js.record(&[
            ("registerAdapter", bind(js, register, std::slice::from_ref(&state))?),
            ("use", bind(js, middleware, std::slice::from_ref(&state))?),
        ])?;
        js.set(&state, "registrar", &registrar)?;
        Ok(state)
    }

    fn from_stage(js: J, state: &J::Value) -> JsResult<J, Self> {
        Ok(Self {
            js,
            id: js.get(state, "id")?,
            host: js.get(state, "host")?,
            hooks: js.get(state, "hooks")?,
        })
    }

    fn check_open(&self, state: &J::Value) -> JsResult<J, ()> {
        if !self.js.truthy(&self.js.get(state, "staging")?) {
            return Err(self.wrap(self.message(" staging registrar is closed")?, None, None)?);
        }
        Ok(())
    }

    fn register(&self, state: &J::Value, routes: J::Value, adapter: J::Value) -> JsResult<J> {
        let js = self.js;
        self.check_open(state)?;
        if js.equal(&js.get(&routes, "length")?, &js.number(0.0)) {
            return Err(self.model_error(
                js.string("an adapter must register at least one provider route"),
                "INVALID_ADAPTER",
            )?);
        }
        let item = js.record(&[
            ("active", js.boolean(true)),
            ("routes", collect(js, &routes)?),
            ("adapter", adapter.clone()),
        ])?;
        self.check_conflicts(state, &routes, &js.undefined())?;
        self.prepare_routes(&routes, adapter, &js.get(state, "owner")?)?;
        js.call(&js.get(state, "adapters")?, "push", std::slice::from_ref(&item))?;
        let handle = deactivate(js, state, &item)?;
        let replace = js.function(move |[state, item, routes]| {
            let plugin = Self::from_stage(js, &state)?;
            plugin.replace(&state, &item, &routes)
        })?;
        js.set(&handle, "replace", &bind(js, replace, &[state.clone(), item])?)?;
        Ok(handle)
    }

    fn replace(&self, state: &J::Value, item: &J::Value, routes: &J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.truthy(&js.get(state, "staging")?) || !js.truthy(&js.get(item, "active")?) {
            return Err(self.model_error(
                js.string("a disposed staged registration cannot replace routes"),
                "REGISTRATION_DISPOSED",
            )?);
        }
        self.check_conflicts(state, routes, item)?;
        self.prepare_routes(routes, js.get(item, "adapter")?, &js.get(state, "owner")?)?;
        js.set(item, "routes", &collect(js, routes)?)?;
        Ok(js.undefined())
    }

    fn middleware(&self, state: &J::Value, callback: J::Value) -> JsResult<J> {
        let js = self.js;
        self.check_open(state)?;
        if js.type_of(&callback) != Type::Function {
            return Err(js.error("TypeError", "plugin middleware must be a function"));
        }
        let item = js.record(&[("active", js.boolean(true)), ("middleware", callback)])?;
        js.call(&js.get(state, "middleware")?, "push", std::slice::from_ref(&item))?;
        deactivate(js, state, &item)
    }

    pub(super) fn prepare_routes(&self, routes: &J::Value, adapter: J::Value, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(
            &self.host,
            "prepareRoutes",
            &[routes.clone(), adapter, js.new_instance("Set", &[])?, owner.clone()],
        )
    }

    fn check_conflicts(&self, state: &J::Value, routes: &J::Value, except: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let occupied = js.new_instance("Set", &[])?;
        for item in js.elements(&js.get(state, "adapters")?)? {
            if !js.truthy(&js.get(&item, "active")?) || js.equal(&item, except) {
                continue;
            }
            for route in js.elements(&js.get(&item, "routes")?)? {
                js.call(&occupied, "add", &[route])?;
            }
        }
        let source = iterator(js, routes)?;
        loop {
            let item = js.call(&source, "next", &[])?;
            if js.truthy(&js.get(&item, "done")?) {
                return Ok(());
            }
            if let Err(error) = self.assert_unique(&occupied, &js.get(&item, "value")?) {
                let _ = js.opt_call(&source, "return", &[]);
                return Err(error);
            }
        }
    }

    pub(super) fn assert_unique(&self, occupied: &J::Value, route: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if !js.truthy(&js.call(occupied, "has", std::slice::from_ref(route))?) {
            return Ok(());
        }
        let message = js.call(
            &js.string("an adapter for provider route \""),
            "concat",
            &[route.clone(), js.string("\" is already staged")],
        )?;
        Err(self.model_error(message, "DUPLICATE_ADAPTER")?)
    }

    fn model_error(&self, message: J::Value, code: &str) -> JsResult<J, J::Error> {
        let js = self.js;
        Ok(js.throw(js.construct(&js.get(&self.hooks, "ModelError")?, &[message, js.string(code)])?))
    }
}

fn deactivate<J: Js>(js: J, state: &J::Value, item: &J::Value) -> JsResult<J> {
    let handle = js.function(move |[state, item, _]| {
        if js.truthy(&js.get(&state, "staging")?) {
            js.set(&item, "active", &js.boolean(false))?;
        }
        Ok(js.undefined())
    })?;
    bind(js, handle, &[state.clone(), item.clone()])
}

fn bind<J: Js>(js: J, callback: J::Value, captures: &[J::Value]) -> JsResult<J> {
    let mut args = vec![js.undefined()];
    args.extend_from_slice(captures);
    js.call(&callback, "bind", &args)
}

fn iterator<J: Js>(js: J, routes: &J::Value) -> JsResult<J> {
    let key = js.get(&js.global_value("Symbol")?, "iterator")?;
    let object = js.global_call("Object", std::slice::from_ref(routes))?;
    let method = js.call(&js.global_value("Reflect")?, "get", &[object, key])?;
    js.invoke(&method, routes, &[])
}

fn collect<J: Js>(js: J, routes: &J::Value) -> JsResult<J> {
    let source = iterator(js, routes)?;
    let next = js.get(&source, "next")?;
    let mut routes = Vec::new();
    loop {
        let item = js.invoke(&next, &source, &[])?;
        if js.truthy(&js.get(&item, "done")?) {
            return js.array(&routes);
        }
        routes.push(js.get(&item, "value")?);
    }
}
