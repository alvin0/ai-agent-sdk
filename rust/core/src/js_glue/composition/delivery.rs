mod attempt;
mod checkpoint;
mod resource;

use super::{Js, JsResult};
use crate::js_glue::{callback::bind_callback, promise::Scope};

#[derive(Clone)]
struct Delivery<J: Js> {
    js: J,
    api: J::Value,
}

pub(in crate::js_glue) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let host = Delivery {
        js,
        api: js.get(args, "1")?,
    };
    let action = js.get(args, "0")?;
    let input = js.get(args, "2")?;
    let other = js.get(args, "3")?;
    match js.text(&action).as_deref() {
        Some("resource") => resource::make(&host, input, other),
        Some("attempt") => attempt::bind(&host, input, other, js.get(args, "4")?),
        Some("checkpoint") => checkpoint::bind(&host, input, other, js.get(args, "4")?),
        Some("stage") => host.stage(input, other, (js.get(args, "4")?, js.get(args, "5")?)),
        _ => Err(js.error("TypeError", "Unknown observation delivery operation")),
    }
}

impl<J: Js> Delivery<J> {
    fn call(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.api, name, args)
    }

    fn policy(&self, name: &str, input: J::Value, effect: J::Value) -> JsResult<J> {
        self.call("compositionPolicy", &[self.js.string(name), input, effect])
    }

    fn invalid(&self) -> J::Error {
        let js = self.js;
        let value = js
            .get(&self.api, "DeliveryDataError")
            .and_then(|constructor| js.construct(&constructor, &[]));
        match value {
            Ok(value) => js.throw(value),
            Err(error) => error,
        }
    }

    fn freeze(&self, value: J::Value) -> JsResult<J> {
        self.call("deepFreeze", &[value])
    }

    fn stage(&self, work: J::Value, identity: J::Value, (open, failure): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let host = self.clone();
        let fail = js.function(move |_| {
            let data = js.record(&[("open", open.clone()), ("failure", failure.clone())])?;
            let effect = bind_callback(js, &data, move |[data, kind, input]| {
                stage_effect(js, &data, &kind, input)
            })?;
            host.policy("deliveryStageFailure", identity.clone(), effect)
        })?;
        let pending = match js.invoke(&work, &js.undefined(), &[]) {
            Ok(value) => value,
            Err(error) => {
                js.caught(error)?;
                js.invoke(&fail, &js.undefined(), &[])?;
                return Ok(js.undefined());
            }
        };
        if !js.is_undefined(&pending) {
            let failed = fail.clone();
            let on_fulfilled = js.function(move |[value, _, _]| stage_result(js, &failed, &value))?;
            js.call(&resolved(js, pending)?, "then", &[on_fulfilled, fail])?;
        }
        Ok(js.undefined())
    }
}

fn stage_effect<J: Js>(js: J, data: &J::Value, kind: &J::Value, input: J::Value) -> JsResult<J> {
    if js.equal(kind, &js.string("open")) {
        return js.invoke(&js.get(data, "open")?, &js.undefined(), &[]);
    }
    let report = freeze(js, input)?;
    if let Err(error) = js.invoke(&js.get(data, "failure")?, &js.undefined(), &[report]) {
        js.caught(error)?;
    }
    Ok(js.null())
}

fn stage_result<J: Js>(js: J, fail: &J::Value, value: &J::Value) -> JsResult<J> {
    if !js.is_undefined(value) {
        js.invoke(fail, &js.undefined(), &[])?;
    }
    Ok(js.undefined())
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

fn resolved<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Promise")?, "resolve", &[value])
}

fn pending_method<J: Js, F: Future<Output = JsResult<J>> + 'static>(
    js: J,
    state: J::Value,
    run: impl FnOnce(Scope<J>) -> F,
) -> JsResult<J> {
    use crate::js_glue::promise::promise;
    let waiting = promise(js, run)?;
    let pending_state = state.clone();
    let clear = js.function(move |_| {
        js.set(&pending_state, "pending", &js.undefined())?;
        Ok(js.undefined())
    })?;
    let pending = js.call(&waiting, "finally", &[clear])?;
    js.set(&state, "pending", &pending)?;
    Ok(pending)
}
