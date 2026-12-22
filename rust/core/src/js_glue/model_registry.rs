use super::{Js, JsResult, model_metadata::array_copy, promise};
use std::{cell::Cell, rc::Rc};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get(args, "0")?).unwrap_or_default();
    let state = js.get(args, "1")?;
    let input = js.get(args, "2")?;
    Registry { js, state }.invoke(&operation, &input)
}

pub(super) struct Registry<J: Js> {
    pub(super) js: J,
    pub(super) state: J::Value,
}

impl<J: Js> Registry<J> {
    fn invoke(&self, operation: &str, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let arg = |key| js.get(input, key);
        match operation {
            "install" => self.route("install", &[arg("0")?, self.get("middleware")?]),
            "use" => self.middleware(arg("0")?),
            "onAdaptersUpdated" => self.route("onAdaptersUpdated", &[arg("0")?]),
            "listProviders" => self.route("listProviders", &[]),
            "retryPolicy" => js.get(&self.route("registration", &[arg("0")?])?, "retryPolicy"),
            "listModels" | "modelCatalog" | "resolveModelInfo" => self.lookup(operation, input),
            "prepareCall" => self.prepare([arg("0")?, arg("1")?, arg("2")?]),
            "stream" => self.stream(arg("0")?, arg("1")?, js.undefined()),
            _ => Err(js.error("TypeError", "Unknown model registry operation")),
        }
    }

    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js
            .invoke(&self.js.get(&self.get("hooks")?, key)?, &self.js.undefined(), args)
    }

    fn route(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("routes")?, method, args)
    }

    fn middleware(&self, middleware: J::Value) -> JsResult<J> {
        let js = self.js;
        let values = self.get("middleware")?;
        js.call(&values, "push", std::slice::from_ref(&middleware))?;
        let captures = js.record(&[("values", values), ("middleware", middleware)])?;
        let released = Cell::new(false);
        let release = js.function(move |[captures, _, _]| {
            if released.replace(true) {
                return Ok(js.undefined());
            }
            let values = js.get(&captures, "values")?;
            let middleware = js.get(&captures, "middleware")?;
            js.set(&captures, "values", &js.undefined())?;
            js.set(&captures, "middleware", &js.undefined())?;
            let index = js.call(&values, "indexOf", &[middleware])?;
            if js.numeric(&index).is_some_and(|index| index >= 0.0) {
                js.call(&values, "splice", &[index, js.number(1.0)])?;
            }
            Ok(js.undefined())
        })?;
        js.bind_private(&release, &[js.undefined(), captures])
    }

    fn lookup(&self, key: &str, args: &J::Value) -> JsResult<J> {
        let js = self.js;
        let key = match key {
            "listModels" => Lookup::List,
            "modelCatalog" => Lookup::Catalog,
            _ => Lookup::Resolved,
        };
        let registry = Self {
            js,
            state: self.state.clone(),
        };
        let args = args.clone();
        promise::promise(js, move |scope| async move { registry.read(key, args, &scope).await })
    }

    async fn read(&self, key: Lookup, args: J::Value, scope: &promise::Scope<J>) -> JsResult<J> {
        let js = self.js;
        let provider = js.get(&args, "0")?;
        let value = js.get(&args, "1")?;
        let registration = self.route("registration", std::slice::from_ref(&provider))?;
        let adapter = js.get(&registration, "adapter")?;
        let (method, parameters) = match key {
            Lookup::List => ("listModels", vec![provider.clone(), value.clone()]),
            Lookup::Catalog => {
                let options = if js.is_undefined(&value) {
                    js.object()?
                } else {
                    value.clone()
                };
                ("modelCatalog", vec![provider.clone(), options])
            }
            Lookup::Resolved => (
                "resolveModel",
                vec![provider.clone(), value.clone(), js.get(&args, "2")?],
            ),
        };
        let (call, owner) = js.scoped_function(move |_| js.call(&adapter, method, &parameters))?;
        let result = scope
            .wait_result(self.hook("callRustHost", &[js.string(method), call]))
            .await;
        drop(owner);
        let result = result?;
        let max_bytes = self.get("maxCatalogBytes")?;
        let meta = match key {
            Lookup::List => "validateCatalogModels",
            Lookup::Catalog => "validateModelCatalogSnapshot",
            Lookup::Resolved => {
                let id = js.get(&js.get(&registration, "provider")?, "id")?;
                let options = js.record(&[("maxBytes", max_bytes), ("defaults", self.get("defaults")?)])?;
                return self.hook("normalizeResolvedModelInfo", &[id, value, result, options]);
            }
        };
        self.hook(meta, &[provider, result, self.get("maxCatalogModels")?, max_bytes])
    }

    fn prepare(&self, [config, signal, context]: [J::Value; 3]) -> JsResult<J> {
        let js = self.js;
        let dispatch = js.function5(move |[state, options, context, prepared, _]| {
            Self { js, state }.stream(options, context, prepared)
        })?;
        let dispatch = js.bind_private(&dispatch, &[js.undefined(), self.state.clone()])?;
        let host = js.record(&[
            ("maxCatalogBytes", self.get("maxCatalogBytes")?),
            ("defaults", self.get("defaults")?),
            ("registration", self.registration_callback()?),
            ("dispatch", dispatch),
        ])?;
        self.hook("prepareRegistryCall", &[config, signal, context, host])
    }

    fn registration_callback(&self) -> JsResult<J> {
        let js = self.js;
        let routes = self.get("routes")?;
        let register = js.function(move |[routes, provider, _]| js.call(&routes, "registration", &[provider]))?;
        js.bind_private(&register, &[js.undefined(), routes])
    }

    fn stream(&self, options: J::Value, context: J::Value, prepared: J::Value) -> JsResult<J> {
        let js = self.js;
        let registration = js.opt_get(&prepared, "registration")?;
        let registration = if js.nullish(&registration) {
            self.route("find", &[js.get(&options, "provider")?])?
        } else {
            registration
        };
        let args = js.record(&[("options", options.clone())])?;
        js.spread(&args, self.hook("registrationEvidence", &[registration])?)?;
        if !js.is_undefined(&context) {
            js.define(&args, "context", &context)?;
        }
        let observation = self.get("observation")?;
        if !js.is_undefined(&observation) {
            js.define(&args, "defaultObservation", &observation)?;
        }
        js.define(&args, "resource", &self.get("observationResource")?)?;
        let route_present = if js.is_undefined(&prepared) {
            self.route("has", &[js.get(&options, "provider")?])?
        } else {
            js.boolean(true)
        };
        js.define(&args, "routePresent", &route_present)?;
        js.define(&args, "registry", &self.state)?;
        js.define(&args, "prepared", &prepared)?;
        self.hook("createModelCallHandle", &[args])
    }

    pub(super) fn raw(
        &self,
        input: &J::Value,
        context: J::Value,
        (dispatched, tasks): (Rc<Cell<bool>>, J::Value),
    ) -> JsResult<J, Route<J>> {
        let js = self.js;
        let options = js.get_static(input, "options")?;
        let prepared = js.get_static(input, "prepared")?;
        let routes = self.get("routes")?;
        let lookup = js.function(move |[routes, provider, _]| {
            let registration = js.call(&routes, "find", &[provider])?;
            js.opt_get(&registration, "adapter")
        })?;
        let lookup = js.bind_private(&lookup, &[js.undefined(), routes])?;
        let middleware = self.get("middleware")?;
        // The installed list is registry-owned. Decide at first demand, never at handle construction.
        if js.numeric(&js.get_static(&middleware, "length")?) == Some(0.0) {
            return Ok(Route::Direct(super::model_stream::ModelStream {
                js,
                options,
                context,
                prepared,
                lookup,
                tasks,
                input: self.state.clone(),
                dispatched: Some(dispatched),
                hooks: js.get_static(&self.get("hooks")?, "adapterHooks")?,
            }));
        }
        let chain = array_copy(js, middleware)?;
        let mark = js.function(move |_| {
            dispatched.set(true);
            Ok(js.undefined())
        })?;
        let host = js.record(&[
            ("chain", chain),
            ("maxCatalogBytes", self.get("maxCatalogBytes")?),
            ("defaults", self.get("defaults")?),
            ("prepared", prepared),
            ("registration", self.registration_callback()?),
            ("registeredAdapter", lookup),
        ])?;
        self.hook("createRegistryStream", &[options, context, mark, host])
            .map(Route::Middleware)
    }
}

#[derive(Clone, Copy)]
enum Lookup {
    List,
    Catalog,
    Resolved,
}

pub(super) enum Route<J: Js> {
    Direct(super::model_stream::ModelStream<J>),
    Middleware(J::Value),
}
