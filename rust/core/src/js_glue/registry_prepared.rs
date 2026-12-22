use super::{Js, JsResult, model_metadata::array_copy, promise};
use crate::runtime::policy::decide;
use std::cell::Cell;

const INVALID: &str = "INVALID_PREPARED_CALL";

pub(super) fn prepare<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let host = js.get(args, "3")?;
    let hooks = js.get(args, "4")?;
    let invocation = js.get(args, "2")?;
    let signal = js.get(args, "1")?;
    let config = js.get(args, "0")?;
    promise::promise(js, move |scope| async move {
        Prepared { js, host, hooks }
            .resolve([config, signal, invocation], &scope)
            .await
    })
}

struct Prepared<J: Js> {
    js: J,
    host: J::Value,
    hooks: J::Value,
}

impl<J: Js> Prepared<J> {
    async fn resolve(&self, [config, signal, invocation]: [J::Value; 3], scope: &promise::Scope<J>) -> JsResult<J> {
        let js = self.js;
        let registration = js.call(&self.host, "registration", &[js.get(&config, "provider")?])?;
        let adapter = js.get(&registration, "adapter")?;
        let prepare = js.get(&adapter, "prepareCall")?;
        let args = [
            js.get(&config, "provider")?,
            js.get(&config, "model")?,
            signal,
            invocation.clone(),
        ];
        let (call, owner) = js.scoped_function(move |_| js.invoke(&prepare, &adapter, &args))?;
        let prepared = scope
            .wait_result(self.hook("callRustHost", &[js.string("prepareCall"), call]))
            .await;
        drop(owner);
        let prepared = prepared?;
        let model = self.metadata(&config, &registration, &prepared)?;
        let resolved = self.hook(
            "resolveCallWithModelInfo",
            &[config.clone(), model.clone(), js.get(&self.host, "defaults")?],
        )?;
        let frozen_config = self.clone_frozen(js.get(&resolved, "config")?)?;
        let context = js.get(&resolved, "context")?;
        let context = if js.is_undefined(&context) {
            context
        } else {
            self.clone_frozen(js.get(&resolved, "context")?)?
        };
        let adapter_defaults = self.adapter_defaults(&config, &frozen_config)?;
        let model_copy = self.clone_frozen(model.clone())?;
        let published = js.record(&[
            ("config", frozen_config.clone()),
            ("model", model_copy),
            ("retryPolicy", js.get(&registration, "retryPolicy")?),
            ("adapterDefaults", adapter_defaults),
        ])?;
        if !js.is_undefined(&context) {
            js.define(&published, "context", &context)?;
        }
        if !js.is_undefined(&js.get(&resolved, "inputModalities")?) {
            let copy = array_copy(js, js.get(&resolved, "inputModalities")?)?;
            js.define(&published, "inputModalities", &freeze(js, copy)?)?;
        }
        let bound = js.record(&[
            ("registration", registration),
            ("config", frozen_config),
            ("modelInfo", model),
            ("prepared", prepared),
            ("invocation", invocation),
            ("host", self.host.clone()),
            ("hooks", self.hooks.clone()),
        ])?;
        js.define(&published, "stream", &self.dispatcher(bound)?)?;
        freeze(js, published)
    }

    fn metadata(&self, config: &J::Value, registration: &J::Value, prepared: &J::Value) -> JsResult<J> {
        let js = self.js;
        let provider = js.get(&js.get(registration, "provider")?, "id")?;
        let id = js.get(config, "model")?;
        let info = js.get(prepared, "model")?;
        let options = js.record(&[
            ("maxBytes", js.get(&self.host, "maxCatalogBytes")?),
            ("defaults", js.get(&self.host, "defaults")?),
        ])?;
        self.hook("normalizeResolvedModelInfo", &[provider, id, info, options])
    }

    fn adapter_defaults(&self, config: &J::Value, resolved: &J::Value) -> JsResult<J> {
        let js = self.js;
        let defaults = js.object()?;
        if js.is_undefined(&js.get(config, "maxTokens")?) && !js.is_undefined(&js.get(resolved, "maxTokens")?) {
            js.set(&defaults, "maxTokens", &js.boolean(true))?;
        }
        self.hook("deepFreeze", &[defaults])
    }

    fn clone_frozen(&self, value: J::Value) -> JsResult<J> {
        self.hook("deepFreeze", &[self.js.global_call("structuredClone", &[value])?])
    }

    fn dispatcher(&self, bound: J::Value) -> JsResult<J> {
        let js = self.js;
        let dispatched = Cell::new(false);
        let stream = js.function(move |[bound, options, context]| {
            let prepared = Self {
                js,
                host: js.get(&bound, "host")?,
                hooks: js.get(&bound, "hooks")?,
            };
            let context = if js.is_undefined(&context) {
                js.get(&bound, "invocation")?
            } else {
                context
            };
            prepared.stream(&bound, [options, context], &dispatched)
        })?;
        js.bind_private(&stream, &[js.undefined(), bound])
    }

    fn stream(&self, bound: &J::Value, [options, context]: [J::Value; 2], dispatched: &Cell<bool>) -> JsResult<J> {
        let js = self.js;
        let config = js.get(bound, "config")?;
        let rejection = decide(4, |fact| {
            if fact == 0 {
                return Ok(u32::from(dispatched.get()));
            }
            let equal = self.hook("callConfigEquals", &[options.clone(), config.clone()])?;
            Ok::<_, J::Error>(u32::from(js.truthy(&equal)))
        })?;
        if rejection != 0 {
            return Err(self.rejected(rejection)?);
        }
        dispatched.set(true);
        let dispatch =
            js.function(move |[prepared, request, active]| js.call(&prepared, "stream", &[request, active]))?;
        let dispatch = js.bind_private(&dispatch, &[js.undefined(), js.get(bound, "prepared")?])?;
        let plan = js.record(&[
            ("registration", js.get(bound, "registration")?),
            ("config", config),
            ("modelInfo", js.get(bound, "modelInfo")?),
            ("dispatch", dispatch),
        ])?;
        js.call(&self.host, "dispatch", &[options, context, plan])
    }

    fn rejected(&self, rejection: u32) -> JsResult<J, J::Error> {
        let js = self.js;
        let message = if rejection == 1 {
            "a prepared call can only be dispatched once"
        } else {
            "prepared call config changed before adapter dispatch"
        };
        let constructor = js.get(&self.hooks, "ModelError")?;
        Ok(js.throw(js.construct(&constructor, &[js.string(message), js.string(INVALID)])?))
    }

    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&self.hooks, key)?, &js.undefined(), args)
    }
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}
