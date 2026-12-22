mod model_stream;
mod program;
mod slot;

use super::{Js, JsResult};
use crate::js_glue::{Type, promise::Scope};

pub(super) use model_stream::dispatch as stream_round;
pub(super) use program::dispatch as program_run;
pub(super) use slot::dispatch as scheduled_slot;

#[derive(Clone)]
struct Tools<J: Js> {
    js: J,
    state: J::Value,
    hooks: J::Value,
}

impl<J: Js> Tools<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, value)
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, name, args)
    }

    fn construct(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.construct(&self.js.get(&self.hooks, name)?, args)
    }

    fn flag(&self, target: &J::Value, name: &str) -> JsResult<J, bool> {
        Ok(self.js.equal(&self.js.opt_get(target, name)?, &self.js.boolean(true)))
    }

    fn effect(
        &self,
        name: &'static str,
        invoke: impl Fn(&Self, &'static str, J::Value) -> JsResult<J> + 'static,
    ) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        let function = js.function(move |[state, payload, _]| {
            invoke(
                &Self {
                    js,
                    state,
                    hooks: hooks.clone(),
                },
                name,
                payload,
            )
        })?;
        js.bind_private(&function, &[js.undefined(), self.state.clone()])
    }

    fn error_effect(&self, invoke: impl Fn(&Self, J::Value, J::Value) -> JsResult<J> + 'static) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        let function = js.function5(move |[state, payload, _, resolve, _]| {
            invoke(
                &Self {
                    js,
                    state,
                    hooks: hooks.clone(),
                },
                payload,
                resolve,
            )
        })?;
        js.bind_private(&function, &[js.undefined(), self.state.clone()])
    }

    async fn task(
        &self,
        scope: &Scope<J>,
        (name, input): (&str, J::Value),
        (callbacks, errors): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let bridge = js.record(&[("errorCallbacks", errors), ("opaqueErrors", js.boolean(true))])?;
        let signal = js.get(&js.new_instance("AbortController", &[])?, "signal")?;
        scope
            .wait_result(self.hook(
                "agentTask",
                &[js.string(name), input, callbacks, signal, js.boolean(false), bridge],
            ))
            .await
    }

    fn resolve(&self, resolver: &J::Value, payload: J::Value) -> JsResult<J> {
        self.js.invoke(resolver, &self.js.undefined(), &[payload])
    }

    fn copy_defined(&self, target: &J::Value, source: &J::Value, keys: &[&str]) -> JsResult<J, ()> {
        let js = self.js;
        for key in keys {
            if !js.is_undefined(&js.get(source, key)?) {
                js.define(target, key, &js.get(source, key)?)?;
            }
        }
        Ok(())
    }

    fn freeze(&self, value: J::Value) -> JsResult<J> {
        self.js.call(&self.js.global_value("Object")?, "freeze", &[value])
    }
}

fn aborted<J: Js>(js: J, signal: &J::Value) -> JsResult<J> {
    js.get(signal, "aborted")
}

fn as_text<J: Js>(js: J, value: &J::Value) -> JsResult<J, String> {
    if js.type_of(value) == Type::String {
        Ok(js.text(value).unwrap_or_default())
    } else {
        Err(js.error("TypeError", "Expected a tool schedule operation"))
    }
}
