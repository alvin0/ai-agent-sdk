use super::{Js, JsResult};

pub(super) struct ReadRace<J: Js> {
    js: J,
    signal: J::Value,
    constructor: J::Value,
    state: J::Value,
    listener: J::Value,
    settle: J::Value,
}

impl<J: Js> ReadRace<J> {
    pub(super) fn new(js: J, signal: J::Value, constructor: J::Value, settle: J::Value) -> JsResult<J, Self> {
        let aborted = js.get_static(&signal, "aborted")?;
        let state = js.record_static(&[("aborted", aborted.clone())])?;
        let callback = js.function(move |[state, signal, constructor]| {
            js.set_static(&state, "aborted", &js.boolean(true))?;
            let reject = js.get_static(&state, "reject")?;
            if !js.is_undefined(&reject) {
                js.invoke(&reject, &js.undefined(), &[reason(js, &signal, &constructor)?])?;
            }
            Ok(js.undefined())
        })?;
        let listener = js.call(
            &callback,
            "bind",
            &[js.undefined(), state.clone(), signal.clone(), constructor.clone()],
        )?;
        if !js.truthy(&aborted) {
            js.listen(&signal, &listener)?;
        }
        Ok(Self {
            js,
            signal,
            constructor,
            state,
            listener,
            settle,
        })
    }

    pub(super) fn next(&self, pending: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.get_object_static(&self.state, "aborted")?) {
            js.call_static(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
            let reason = reason(js, &self.signal, &self.constructor)?;
            return js.call_static(&js.global_value("Promise")?, "reject", &[reason]);
        }
        js.invoke(&self.settle, &js.undefined(), &[self.state.clone(), pending])
    }

    pub(super) fn dispose(&self) -> JsResult<J, ()> {
        let js = self.js;
        js.set_static(&self.state, "reject", &js.undefined())?;
        js.unlisten(&self.signal, &self.listener)
    }
}

fn reason<J: Js>(js: J, signal: &J::Value, constructor: &J::Value) -> JsResult<J> {
    let reason = js.get_static(signal, "reason")?;
    if !js.is_undefined(constructor) {
        return js.construct(constructor, &[reason]);
    }
    if js.nullish(&reason) {
        js.new_instance("Error", &[js.string("operation aborted")])
    } else {
        Ok(reason)
    }
}
