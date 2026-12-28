mod callbacks;
mod modality;
mod session;
use super::{Adapter, Js, JsResult, accounting, promise, resolved};
use crate::js_glue::{agent::overlay, callback::bind_shared};
use serde_json::{Value, json};

use super::super::{http_surface_data::sse_bounds, open::open, request_slots::Slots};

struct Request<J: Js> {
    adapter: Adapter<J>,
    options: J::Value,
    context: J::Value,
    connection: J::Value,
    model: J::Value,
    callbacks: std::cell::OnceCell<J::Value>,
    body: J::Value,
    request: J::Value,
    translator: J::Value,
    result: J::Value,
    handles: Slots<J>,
}

impl<J: Js> Adapter<J> {
    pub(super) fn open(
        &self,
        (options, context): (J::Value, J::Value),
        generation: &super::Generation<J::Value>,
        body: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let mut request = Request {
            adapter: self.clone(),
            options,
            context,
            connection: generation.connection.clone(),
            model: generation.model.clone(),
            callbacks: Default::default(),
            body,
            request: js.undefined(),
            translator: js.undefined(),
            result: js.undefined(),
            handles: Slots::new(js),
        };
        self.policy("adapterRequest", &Value::Null, |kind, input| {
            request.dispatch(kind, &input)
        })?;
        request.finish()
    }
}

impl<J: Js> Request<J> {
    fn callbacks(&self) -> JsResult<J> {
        if let Some(table) = self.callbacks.get() {
            return Ok(table.clone());
        }
        let table = self.adapter.js.new_instance("Map", &[])?;
        Ok(self.callbacks.get_or_init(|| table).clone())
    }

    fn dispatch(&mut self, kind: &str, input: &Value) -> JsResult<J, Value> {
        let js = self.adapter.js;
        match kind {
            "accounting" => accounting(js, &self.context)?,
            "found" => return self.found(input),
            "modalityNames" => return self.modality_names(),
            "accepted" => return self.accepted(input),
            "tokens" => return self.tokens(input),
            "requestFields" => return self.fields(input),
            "makeRequest" => self.make(input)?,
            "limits" => return sse_bounds(js, self.connection.clone(), &self.options, &self.adapter.host),
            "codec" => {
                let codec = self.adapter_member("codec")?;
                let codec = if js.nullish(&codec) {
                    js.undefined()
                } else {
                    self.adapter
                        .configured("configuredCodec", &codec, std::slice::from_ref(&self.request))?
                };
                return Ok(self.handles.optional(codec));
            }
            "errorCode" => {
                let code = self.error_code()?;
                return Ok(self.handles.optional(code));
            }
            "translator" => self.install_translator()?,
            "requestLogger" => return Ok(json!(self.logger("observeRequest", "requestUnread")?)),
            "responseLogger" => return Ok(json!(self.install_response_logger()?)),
            "bridge" => self.result = self.bridge(input)?,
            _ => return Err(js.error("Error", "Unexpected provider request effect")),
        }
        Ok(Value::Null)
    }

    fn modality_names(&self) -> JsResult<J, Value> {
        let js = self.adapter.js;
        let names = js.array(&[self.adapter.display()?, js.get_static(&self.options, "model")?])?;
        super::super::values::json_value(js, names)
    }

    fn found(&self, input: &Value) -> JsResult<J, Value> {
        let js = self.adapter.js;
        let scan = modality::probe(js, input == "image")?;
        let result = js.call(&js.get_static(&self.options, "messages")?, "some", &[scan])?;
        Ok(json!(js.truthy(&result)))
    }

    fn accepted(&self, input: &Value) -> JsResult<J, Value> {
        let js = self.adapter.js;
        let modalities = js.get_static(&self.model, "inputModalities")?;
        Ok(json!(
            js.is_undefined(&modalities)
                || js.truthy(&js.call(
                    &js.get_static(&self.model, "inputModalities")?,
                    "includes",
                    &[js.string(input.as_str().unwrap_or_default())]
                )?)
        ))
    }

    fn tokens(&mut self, layer: &Value) -> JsResult<J, Value> {
        let js = self.adapter.js;
        let value = match layer.as_str() {
            Some("request") => js.get_static(&self.options, "maxTokens")?,
            Some("model") => js.get_static(&self.model, "defaultMaxTokens")?,
            _ => js.get_static(&self.connection, "defaultMaxTokens")?,
        };
        if js.nullish(&value) {
            Ok(Value::Null)
        } else {
            Ok(self.handles.put(value))
        }
    }

    fn fields(&mut self, names: &Value) -> JsResult<J, Value> {
        let js = self.adapter.js;
        names
            .as_array()
            .into_iter()
            .flatten()
            .map(|name| {
                if js.is_undefined(&self.field(name)?) {
                    Ok(Value::Null)
                } else {
                    let value = self.field(name)?;
                    Ok(self.handles.put(value))
                }
            })
            .collect::<JsResult<J, Vec<_>>>()
            .map(Value::Array)
    }

    fn field(&self, name: &Value) -> JsResult<J> {
        let js = self.adapter.js;
        if name == "agentId" {
            return js.opt_get_static(&self.context, "agentId");
        }
        js.opt_get(&js.opt_get_static(&self.context, "providerOptions")?, "body")
    }

    fn make(&mut self, fields: &Value) -> JsResult<J, ()> {
        let js = self.adapter.js;
        self.request = js.record_static(&[
            ("options", self.options.clone()),
            ("model", self.model.clone()),
            ("connection", self.connection.clone()),
        ])?;
        for (key, id) in fields.as_object().into_iter().flatten() {
            js.set(&self.request, key, &self.handles.get(id))?;
        }
        Ok(())
    }

    fn adapter_member(&self, symbol: &str) -> JsResult<J> {
        let js = self.adapter.js;
        let symbol = js.get(&self.adapter.host, symbol)?;
        js.call(
            &js.global_value("Reflect")?,
            "get",
            &[self.adapter.receiver.clone(), symbol],
        )
    }

    fn logger(&self, kind: &str, unread: &str) -> JsResult<J, bool> {
        let js = self.adapter.js;
        Ok(!js.equal(
            &js.get(&self.adapter.receiver, kind)?,
            &js.get(&self.adapter.base, kind)?,
        ) && !js.truthy(
            &self
                .adapter
                .effect(unread, std::slice::from_ref(&self.adapter.receiver))?,
        ))
    }

    fn install_response_logger(&self) -> JsResult<J, bool> {
        let js = self.adapter.js;
        if !self.logger("observeResponse", "responseUnread")? {
            return Ok(false);
        }
        let adapter = self.adapter.clone();
        let options = self.options.clone();
        let log = js.function(move |[value, _, _]| {
            js.set_static(&value, "model", &js.get_static(&options, "model")?)?;
            super::response_log(&adapter, value)
        })?;
        js.call_static(&self.callbacks()?, "set", &[js.string("responseLog"), log])?;
        Ok(true)
    }

    fn bridge(&self, input: &Value) -> JsResult<J> {
        let js = self.adapter.js;
        let field = |id| input.get(id).unwrap_or(&Value::Null);
        let display_name = self.adapter.display()?;
        let provider = js.get_static(&self.options, "provider")?;
        let model = js.get_static(&self.options, "model")?;
        let logging = field(4) == &Value::Bool(true);
        let direct = self
            .adapter
            .prepared
            .as_ref()
            .filter(|_| !logging && js.is_undefined(&self.translator) && field(3) != &Value::Bool(true));
        let config = if direct.is_some() {
            js.undefined()
        } else {
            self.callback_config([display_name.clone(), provider.clone(), model.clone()], logging)?
        };
        let signal = js.get_static(&self.options, "signal")?;
        if direct.is_none() {
            if !js.is_undefined(&signal) {
                js.set_static(&config, "signal", &signal)?;
            }
            js.set_static(&config, "context", &self.context)?;
            self.attach_request_logger(&config, logging)?;
            js.set_static(&config, "errorCode", &self.handles.get(field(2)))?;
        }
        let pipeline = super::super::open::Pipeline {
            bounds: field(0),
            idle: js.get_static(&self.connection, "streamIdleTimeoutMs")?,
            codec: self.handles.get(field(1)),
            log_response: field(3) == &Value::Bool(true),
        };
        let hooks = js.get_static(&self.adapter.host, "bridgeHooks")?;
        if let Some(operation) = direct {
            let admission = super::super::open::Admission {
                input: config,
                display_name,
                signal,
                connection: self.connection.clone(),
                context: self.context.clone(),
            };
            let build = Build {
                adapter: self.adapter.clone(),
                request: self.request.clone(),
                body: self.body.clone(),
                classifier: self.handles.get(field(2)),
                session: operation.body.clone(),
            };
            return super::super::open::prepared(js, admission, (pipeline, hooks, provider, model), build);
        }
        self.callback_bridge(config, pipeline.publish(js)?, hooks)
    }

    fn callback_bridge(&self, config: J::Value, pipeline: J::Value, hooks: J::Value) -> JsResult<J> {
        let js = self.adapter.js;
        if !js.is_undefined(&self.body) {
            let mut rust = js.get_static(&self.body, "rust")?;
            if js.is_undefined(&rust) {
                rust = self.adapter.hook("prepared", &[])?;
                js.set_static(&self.body, "rust", &rust)?;
            }
            js.set_static(&config, "preparedBody", &rust)?;
        }
        open(js, [config, pipeline, self.callbacks()?], hooks)
    }

    fn finish(self) -> JsResult<J> {
        let js = self.adapter.js;
        // Built-in codecs have no host translator to tear down. The bridge
        // already owns the complete close operation on this path.
        if js.is_undefined(&self.translator) {
            return Ok(self.result);
        }
        let dispatch = self.result.clone();
        let close = js.function(move |_| {
            let pending = js.call_static(&dispatch, "close", &[]);
            let translator = self.translator.clone();
            promise(js, move |scope| async move {
                scope.wait_result(pending).await?;
                js.opt_call(&translator, "close", &[])?;
                Ok(js.undefined())
            })
        })?;
        overlay(js, self.result, &[("close", close)])
    }
}

fn build_body<J: Js>(
    adapter: &Adapter<J>,
    request: &J::Value,
    body: &J::Value,
    (signal, log_request): (J::Value, bool),
) -> JsResult<J> {
    let js = adapter.js;
    let shared = !js.is_undefined(body);
    if shared {
        let pending = js.get_static(body, "prepared")?;
        if !js.nullish(&pending) {
            return Ok(pending);
        }
    }
    let result = (|| {
        js.call_static(&signal, "throwIfAborted", &[])?;
        let build = js.get_static(&adapter.receiver, "buildBody")?;
        if !log_request
            && let Some(encoded) = super::super::configuration::adapter_encoded_body(
                js,
                (&adapter.receiver, &adapter.host, &adapter.configured),
                (&build, request),
            )?
        {
            // The codec completed synchronously. Cache its host string
            // directly. The consumer awaits the result in either case.
            return js.record_static(&[("encoded", encoded), ("passthrough", js.boolean(true))]);
        }
        let state = body.clone();
        let request = request.clone();
        let adapter = adapter.clone();
        promise(js, move |scope| async move {
            let built = js.invoke(&build, &adapter.receiver, &[request])?;
            let raced = adapter.effect("race", &[resolved(js, built)?, signal]);
            let value = scope.wait_result(raced).await?;
            if shared {
                js.set_static(&state, "value", &value)?;
            }
            let encoded = js.call(&js.global_value("JSON")?, "stringify", std::slice::from_ref(&value))?;
            js.record_static(&[("value", value), ("encoded", encoded)])
        })
    })();
    let pending = match result {
        Ok(value) => value,
        Err(error) => js.call_static(&js.global_value("Promise")?, "reject", &[js.caught(error)?])?,
    };
    if shared {
        js.set_static(body, "prepared", &pending)?;
    }
    Ok(pending)
}

pub(in crate::js_glue::provider) struct Build<J: Js> {
    pub(in crate::js_glue::provider) classifier: J::Value,
    session: crate::provider_http::PreparedBody,
    adapter: Adapter<J>,
    request: J::Value,
    body: J::Value,
}

impl<J: Js> Build<J> {
    pub(in crate::js_glue::provider) fn resources(&self) -> (crate::provider_http::PreparedBody, J::Value) {
        (self.session.clone(), self.adapter.api.clone())
    }
    pub(in crate::js_glue::provider) fn path(&self) -> JsResult<J> {
        self.adapter.path(&self.request)
    }
    pub(in crate::js_glue::provider) fn encode(&self, signal: J::Value) -> JsResult<J> {
        build_body(&self.adapter, &self.request, &self.body, (signal, false))
    }
    pub(in crate::js_glue::provider) fn release(&self) -> JsResult<J> {
        let js = self.adapter.js;
        js.call(
            &js.global_value("Reflect")?,
            "deleteProperty",
            &[self.body.clone(), js.string("prepared")],
        )
    }
}
