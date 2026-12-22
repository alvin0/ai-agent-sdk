use super::Running;
use crate::js_glue::{Js, JsResult, Type};
use std::cell::Cell;

thread_local! {
    static NEXT_ERROR: Cell<u32> = const { Cell::new(0) };
}

impl<J: Js> Running<J> {
    pub(super) fn error_json(&self, error: J::Value, callback: Option<&J::Value>) -> JsResult<J> {
        let js = self.js;
        let handle = NEXT_ERROR
            .with(|next| {
                let handle = next.get();
                next.set(handle.checked_add(1)?);
                Some(handle)
            })
            .ok_or_else(|| js.error("Error", "JavaScript host error handles exhausted"))?;
        let id = js.number(f64::from(handle));
        if !J::CALLBACK_TASKS_ONLY
            && let Some(port) = &self.provider
        {
            self.errors.borrow_mut().insert(handle, error.clone());
            if self
                .outlet
                .as_ref()
                .and_then(|outlet| outlet.receiver.upgrade())
                .is_some_and(|receiver| receiver.consumer_stopped(&error))
            {
                return js.stringify(js.record(&[("handle", id), ("consumerStopped", js.boolean(true))])?);
            }
            return js.stringify(js.record(&[("handle", id), ("providerFailure", port.failure(error)?)])?);
        }
        if !J::CALLBACK_TASKS_ONLY
            && let Some((job, _)) = &self.retry
        {
            self.errors.borrow_mut().insert(handle, error.clone());
            let evidence = match callback {
                Some(callback) => job.describe(callback.clone(), error)?,
                None => js.undefined(),
            };
            let output = if js.is_undefined(&evidence) {
                js.object()?
            } else {
                evidence
            };
            js.set_static(&output, "handle", &id)?;
            return js.stringify(output);
        }
        self.describe_general((id, handle), error, callback)
    }
    fn describe_general(
        &self,
        (id, handle): (J::Value, u32),
        error: J::Value,
        callback: Option<&J::Value>,
    ) -> JsResult<J> {
        let js = self.js;
        let captured = match callback {
            Some(callback) => js.truthy(&js.opt_call(
                &self.options,
                "captureCallbackError",
                &[callback.clone(), error.clone()],
            )?),
            None => false,
        };
        if !captured {
            self.errors.borrow_mut().insert(handle, error.clone());
        }
        let consumer = js.get(&self.options, "consumerReturnReason")?;
        if !js.is_undefined(&consumer) && js.equal(&error, &consumer) {
            return js.stringify(js.record(&[("handle", id), ("consumerStopped", js.boolean(true))])?);
        }

        let provider = js.get(&self.options, "providerFailure")?;
        if js.truthy(&provider) {
            let failure = js.invoke(&provider, &self.options, std::slice::from_ref(&error))?;
            let output = js.record(&[("handle", id), ("providerFailure", failure)])?;
            js.spread(&output, js.opt_call(&self.options, "errorDetails", &[error])?)?;
            return js.stringify(output);
        }

        let evidence = match callback {
            Some(callback) => js.opt_call(
                &self.options,
                "describeCallbackError",
                &[callback.clone(), error.clone()],
            )?,
            None => js.undefined(),
        };
        let output = if js.truthy(&js.get(&self.options, "opaqueErrors")?) {
            js.object()?
        } else {
            metadata(js, &error)?
        };
        js.spread(&output, evidence)?;
        js.spread(&output, js.opt_call(&self.options, "errorDetails", &[error])?)?;
        js.set(&output, "handle", &id)?;
        js.stringify(output)
    }

    pub(super) fn original(self: &std::rc::Rc<Self>, value: J::Value) -> JsResult<J> {
        let js = self.js;
        if !J::CALLBACK_TASKS_ONLY
            && let Some(port) = &self.provider
            && self.is_fault(&value)?
        {
            return port.rehydrate(&value, self.original(js.get_static(&value, "cause")?)?);
        }
        let rehydrate = if self.outlet.is_some() || self.retry.is_some() {
            js.undefined()
        } else {
            js.get(&self.options, "rehydrateError")?
        };
        if js.truthy(&rehydrate) && self.is_fault(&value)? {
            return js.invoke(&rehydrate, &self.options, &[value, self.resolver()?]);
        }
        if let Some(original) = self.lookup(&value)? {
            return Ok(original);
        }
        if has(js, &value, "cause")?
            && let Some(original) = self.lookup(&js.get(&value, "cause")?)?
        {
            return Ok(original);
        }
        if self.outlet.is_some() || self.retry.is_some() {
            return Ok(value);
        }
        let fallback = js.get(&self.options, "rehydrateUnhandledError")?;
        if js.is_undefined(&fallback) {
            Ok(value)
        } else {
            js.invoke(&fallback, &self.options, &[value])
        }
    }

    fn is_fault(&self, value: &J::Value) -> JsResult<J, bool> {
        for key in [
            "providerHttpError",
            "decisionError",
            "copilotError",
            "endpointProviderError",
            "nodeFault",
        ] {
            if has(self.js, value, key)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn resolver(self: &std::rc::Rc<Self>) -> JsResult<J> {
        let this = std::rc::Rc::downgrade(self);
        let js = self.js;
        js.function(move |[value, _, _]| match this.upgrade() {
            Some(this) => this.original(value),
            None => Ok(value),
        })
    }

    fn lookup(&self, value: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        if !has(js, value, "handle")? {
            return Ok(None);
        }
        let id = js.get(value, "handle")?;
        let Some(id) = js
            .numeric(&id)
            .filter(|id| *id >= 0.0 && id.fract() == 0.0 && *id <= f64::from(u32::MAX))
        else {
            return Ok(None);
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "Validated integral u32 range"
        )]
        let id = id as u32;
        Ok(self.errors.borrow().get(&id).cloned())
    }
}

pub(super) fn has<J: Js>(js: J, value: &J::Value, key: &str) -> JsResult<J, bool> {
    Ok(js.type_of(value) == Type::Object && js.has(value, key)?)
}

fn metadata<J: Js>(js: J, error: &J::Value) -> JsResult<J> {
    let read = || {
        if matches!(js.type_of(error), Type::Object | Type::Function) {
            let mut name = js.get(error, "name")?;
            let mut message = js.get(error, "message")?;
            let code = js.get(error, "code")?;
            if js.type_of(&name) != Type::String {
                name = js.string("Error");
            }
            if js.type_of(&message) != Type::String {
                message = js.string("JavaScript host effect failed");
            }
            let output = js.record(&[("name", name), ("message", message)])?;
            if js.type_of(&code) == Type::String || js.numeric(&code).is_some_and(f64::is_finite) {
                js.define(&output, "code", &code)?;
            }
            Ok(output)
        } else {
            let message = js.global_call("String", std::slice::from_ref(error))?;
            js.record(&[("name", js.string("Error")), ("message", message)])
        }
    };
    read().or_else(|_: J::Error| {
        js.record(&[
            ("name", js.string("Error")),
            ("message", js.string("JavaScript host effect failed")),
        ])
    })
}
