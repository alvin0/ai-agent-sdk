use super::{Js, JsResult, promise};
use std::cell::Cell;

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
            "listModels" | "modelCatalog" => self.lookup(operation, input),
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
        let key = if key == "listModels" {
            Lookup::List
        } else {
            Lookup::Catalog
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
        };
        self.hook(meta, &[provider, result, self.get("maxCatalogModels")?, max_bytes])
    }
}

#[derive(Clone, Copy)]
enum Lookup {
    List,
    Catalog,
}
