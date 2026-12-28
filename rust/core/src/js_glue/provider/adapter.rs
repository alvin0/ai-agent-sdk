mod request;
pub(super) use request::Build;
mod stream;

use super::{Js, JsResult};
use crate::js_glue::promise::Scope;
use crate::js_glue::{callback::bind_callback, promise::promise};
use serde_json::{Value, json};
use std::rc::Rc;

// Connection and catalog resolution happen once, before a caller can
// dispatch. A retry shares that generation, never the invocation context.
struct Generation<V> {
    connection: V,
    model: V,
}

// A continuation belongs to one prepared invocation. Never retain the
// adapter itself here: it owns Prepared. A new public call gets a new cell.
struct Continuation<V> {
    request: V,
    context: V,
    classifier: V,
    display: V,
    hooks: V,
    operation: Rc<crate::provider_http::copilot::Operation>,
}

struct Prepared<V> {
    continuation: std::cell::OnceCell<Continuation<V>>,
    generation: Generation<V>,
    body: crate::provider_http::PreparedBody,
    retained: V,
    session: crate::provider_http::copilot::Session,
    wire: std::cell::OnceCell<(V, u32)>,
}

#[derive(Clone)]
struct Adapter<J: Js> {
    js: J,
    host: J::Value,
    receiver: J::Value,
    base: J::Value,
    api: J::Value,
    configured: Rc<std::cell::OnceCell<super::configuration::adapter::Configuration<J::Value>>>,
    prepared: Option<Rc<Prepared<J::Value>>>,
}

pub(super) fn call<J: Js>(js: J, method: &'static str, owner: &J::Value, args: &J::Value) -> JsResult<J> {
    Adapter {
        js,
        configured: Rc::default(),
        prepared: None,
        receiver: js.get_object_static(owner, "0")?,
        base: js.get_object_static(owner, "1")?,
        host: js.get_object_static(owner, "2")?,
        api: js.get_object_static(owner, "3")?,
    }
    .method(method, &js.elements(args)?)
}

impl<J: Js> Adapter<J> {
    fn method(self, mode: &'static str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let arg = |i| args.get(i).cloned().unwrap_or_else(|| js.undefined());
        if mode == "stream" {
            let stream = self.stream_method(js.undefined())?;
            return js.invoke(&stream, &js.undefined(), &[arg(0), arg(1)]);
        }
        let provider = arg(0);
        let model = if mode == "list" { js.undefined() } else { arg(1) };
        let signal = if mode == "list" { arg(1) } else { arg(2) };
        let context = arg(3);
        promise(js, move |scope| async move {
            let connection = self
                .connect(&scope, mode, [provider.clone(), model.clone(), signal, context.clone()])
                .await?;
            if mode == "list" {
                return self.catalog(&provider, &connection);
            }
            let generation = self.resolve((&provider, &model), connection)?;
            if mode == "resolve" {
                return Ok(generation.model);
            }
            self.prepared(generation, context)
        })
    }

    fn display(&self) -> JsResult<J> {
        self.js.get_static(&self.receiver, "displayName")
    }

    fn invoke(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.receiver, name, args)
    }

    fn configured(&self, name: &'static str, method: &J::Value, args: &[J::Value]) -> JsResult<J> {
        super::configuration::adapter::invoke(
            self.js,
            (&self.receiver, &self.host, &self.configured),
            (name, method),
            args,
        )
    }

    fn path(&self, request: &J::Value) -> JsResult<J> {
        let method = self.js.get_static(&self.receiver, "endpointPath")?;
        self.configured("configuredPath", &method, std::slice::from_ref(request))
    }

    fn effect(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.host, name, args)
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.api, name, args)
    }

    fn policy(
        &self,
        name: &str,
        facts: &Value,
        effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
    ) -> JsResult<J, Value> {
        super::values::policy((self.js, &self.api), name, facts, effect)
    }

    async fn connect(
        &self,
        scope: &Scope<J>,
        mode: &str,
        [provider, model, signal, context]: [J::Value; 4],
    ) -> JsResult<J> {
        let mut pending = self.js.undefined();
        self.policy("adapterConnect", &json!(mode), |kind, _| {
            match kind {
                "accounting" => accounting(self.js, &context)?,
                "connect" => {
                    pending = self.configured(
                        "configuredConnect",
                        &self.js.get_static(&self.receiver, "connect")?,
                        &[provider.clone(), signal.clone(), context.clone(), model.clone()],
                    )?
                }
                "catalog" | "resolve" => (),
                _ => return Err(self.js.error("Error", "Unexpected provider connection effect")),
            }
            Ok(Value::Null)
        })?;
        let connected = scope.wait_result(Ok(pending)).await?;
        // The original configured baseHeaders always returns an empty
        // record. Its capture is an identity operation. Respect overrides.
        let js = self.js;
        let method = js.get_static(&self.receiver, "baseHeaders")?;
        let table = js.get_static(&self.host, "configuredMethods")?;
        if !js.nullish(&table)
            && !js.is_undefined(&method)
            && js.equal(&method, &js.get_static(&table, "configuredHeaders")?)
        {
            // Already assimilated by the connection await above.
            return Ok(connected);
        }
        let captured = self.effect("capture", &[connected, js.invoke(&method, &self.receiver, &[])?])?;
        // Capture can return a custom thenable. Assimilate once before
        // exposing either catalog rows or a prepared generation.
        scope.wait_result(Ok(captured)).await
    }

    fn catalog(&self, provider: &J::Value, connection: &J::Value) -> JsResult<J> {
        let js = self.js;
        let data = js.record_static(&[("host", self.host.clone()), ("provider", provider.clone())])?;
        let map = bind_callback(js, &data, move |[data, entry, _]| {
            js.call(
                &js.get_static(&data, "host")?,
                "catalog",
                &[js.get_static(&data, "provider")?, entry],
            )
        })?;
        let models = js.get_static(connection, "models")?;
        if !js.nullish(&models) && !super::values::is_array(js, &models)? {
            return Err(js.error("TypeError", "this.captureConnection(...).models.map is not a function"));
        }
        js.call(&models, "map", &[map])
    }

    fn resolve(
        &self,
        (provider, model): (&J::Value, &J::Value),
        connection: J::Value,
    ) -> JsResult<J, Generation<J::Value>> {
        let info = self.invoke("modelInfoFor", &[connection.clone(), provider.clone(), model.clone()])?;
        let model = self.configured(
            "configuredDecorate",
            &self.js.get_static(&self.receiver, "decorateModel")?,
            &[info, connection.clone()],
        )?;
        Ok(Generation { connection, model })
    }

    fn prepared(mut self, generation: Generation<J::Value>, context: J::Value) -> JsResult<J> {
        let js = self.js;
        let model = generation.model.clone();
        self.retain(generation)?;
        let stream = self.stream_method(context)?;
        js.record_static(&[("model", model), ("stream", stream)])
    }

    fn retain(&mut self, generation: Generation<J::Value>) -> JsResult<J, ()> {
        self.prepared = Some(Rc::new(Prepared {
            generation,
            continuation: Default::default(),
            body: crate::provider_http::PreparedBody::default(),
            retained: self.js.object()?,
            session: Default::default(),
            wire: Default::default(),
        }));
        Ok(())
    }

    fn begin_stream(&self, options: J::Value, context: J::Value) -> JsResult<J> {
        let js = self.js;
        if let Some(prepared) = &self.prepared {
            if let Some(result) = self.resume(prepared, &options, &context)? {
                return Ok(result);
            }
            return self.open((options, context), &prepared.generation, prepared.retained.clone());
        }
        // Resolve exactly once on first demand. The unprepared entry has
        // the same single-call wire cache as prepareCall; it need not proxy
        // every HTTP effect through a separate resolving task.
        let mut adapter = self.clone();
        promise(js, move |scope| async move {
            accounting(js, &context)?;
            let provider = js.get_static(&options, "provider")?;
            let signal = js.get_static(&options, "signal")?;
            let model = js.get_static(&options, "model")?;
            let connection = adapter
                .connect(&scope, "resolve", [provider, model, signal, context.clone()])
                .await?;
            let generation = adapter.resolve(
                (
                    &js.get_static(&options, "provider")?,
                    &js.get_static(&options, "model")?,
                ),
                connection,
            )?;
            adapter.retain(generation)?;
            adapter.begin_stream(options, context)
        })
    }
}

fn resolved<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Promise")?, "resolve", &[value])
}

fn accounting<J: Js>(js: J, context: &J::Value) -> JsResult<J, ()> {
    js.opt_call(context, "declareProviderAttemptAccounting", &[])?;
    Ok(())
}

fn response_log<J: Js>(adapter: &Adapter<J>, value: J::Value) -> JsResult<J> {
    use crate::js_glue::agent::overlay;
    let js = adapter.js;
    let record = adapter.effect("log", &[value])?;
    let map = js.function(move |[frame, _, _]| {
        let copy = overlay(js, frame.clone(), &[])?;
        let event = js.get_static(&frame, "event")?;
        let event = if js.nullish(&event) { js.undefined() } else { event };
        js.set_static(&copy, "event", &event)?;
        Ok(copy)
    })?;
    let frames = js.call(&js.get_static(&record, "frames")?, "map", &[map])?;
    let record = overlay(js, record, &[("frames", frames)])?;
    match adapter.invoke("observeResponse", &[record]) {
        Ok(result) => {
            let ignore = js.function(move |_| Ok(js.undefined()))?;
            js.call(&resolved(js, result)?, "catch", &[ignore])?;
        }
        Err(error) => {
            js.caught(error)?;
        }
    }
    Ok(js.undefined())
}
