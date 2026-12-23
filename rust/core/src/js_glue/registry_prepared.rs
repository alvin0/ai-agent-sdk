use super::{Js, JsResult, model_metadata::array_copy, promise};
use crate::runtime::policy::decide;
use std::cell::Cell;

const INVALID: &str = "INVALID_PREPARED_CALL";

pub(super) fn prepare<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let host = js.get_static(args, "3")?;
    let hooks = js.get_static(args, "4")?;
    let invocation = js.get_static(args, "2")?;
    let signal = js.get_static(args, "1")?;
    let config = js.get_static(args, "0")?;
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
        let registration = js.call_static(&self.host, "registration", &[js.get_static(&config, "provider")?])?;
        let adapter = js.get_static(&registration, "adapter")?;
        let prepare = js.get_static(&adapter, "prepareCall")?;
        let args = [
            js.get_static(&config, "provider")?,
            js.get_static(&config, "model")?,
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
            &[config.clone(), model.clone(), js.get_static(&self.host, "defaults")?],
        )?;
        let frozen_config = self.clone_frozen(js.get_static(&resolved, "config")?)?;
        let context = js.get_static(&resolved, "context")?;
        let context = if js.is_undefined(&context) {
            context
        } else {
            self.clone_frozen(js.get_static(&resolved, "context")?)?
        };
        let adapter_defaults = self.adapter_defaults(&config, &frozen_config)?;
        let model_copy = self.clone_frozen(model.clone())?;
        let published = js.record_static(&[
            ("config", frozen_config.clone()),
            ("model", model_copy),
            ("retryPolicy", js.get_static(&registration, "retryPolicy")?),
            ("adapterDefaults", adapter_defaults),
        ])?;
        if !js.is_undefined(&context) {
            js.define(&published, "context", &context)?;
        }
        if !js.is_undefined(&js.get_static(&resolved, "inputModalities")?) {
            let copy = array_copy(js, js.get_static(&resolved, "inputModalities")?)?;
            js.define(&published, "inputModalities", &freeze(js, copy)?)?;
        }
        let bound = js.record_static(&[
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
        let provider = js.get_static(&js.get_static(registration, "provider")?, "id")?;
        let id = js.get_static(config, "model")?;
        let info = js.get_static(prepared, "model")?;
        let options = js.record_static(&[
            ("maxBytes", js.get_static(&self.host, "maxCatalogBytes")?),
            ("defaults", js.get_static(&self.host, "defaults")?),
        ])?;
        self.hook("normalizeResolvedModelInfo", &[provider, id, info, options])
    }

    fn adapter_defaults(&self, config: &J::Value, resolved: &J::Value) -> JsResult<J> {
        let js = self.js;
        let defaults = js.object()?;
        if js.is_undefined(&js.get_static(config, "maxTokens")?)
            && !js.is_undefined(&js.get_static(resolved, "maxTokens")?)
        {
            js.set_static(&defaults, "maxTokens", &js.boolean(true))?;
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
                host: js.get_static(&bound, "host")?,
                hooks: js.get_static(&bound, "hooks")?,
            };
            let context = if js.is_undefined(&context) {
                js.get_static(&bound, "invocation")?
            } else {
                context
            };
            prepared.stream(&bound, [options, context], &dispatched)
        })?;
        js.bind_private(&stream, &[js.undefined(), bound])
    }

    fn stream(&self, bound: &J::Value, [options, context]: [J::Value; 2], dispatched: &Cell<bool>) -> JsResult<J> {
        let js = self.js;
        let config = js.get_static(bound, "config")?;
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
            js.function(move |[prepared, request, active]| js.call_static(&prepared, "stream", &[request, active]))?;
        let dispatch = js.bind_private(&dispatch, &[js.undefined(), js.get_static(bound, "prepared")?])?;
        let plan = js.record_static(&[
            ("registration", js.get_static(bound, "registration")?),
            ("config", config),
            ("modelInfo", js.get_static(bound, "modelInfo")?),
            ("dispatch", dispatch),
        ])?;
        js.call_static(&self.host, "dispatch", &[options, context, plan])
    }

    fn rejected(&self, rejection: u32) -> JsResult<J, J::Error> {
        let js = self.js;
        let message = if rejection == 1 {
            "a prepared call can only be dispatched once"
        } else {
            "prepared call config changed before adapter dispatch"
        };
        let constructor = js.get_static(&self.hooks, "ModelError")?;
        Ok(js.throw(js.construct(&constructor, &[js.string(message), js.string(INVALID)])?))
    }

    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get(&self.hooks, key)?, &js.undefined(), args)
    }
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call_static(&js.global_value("Object")?, "freeze", &[value])
}
