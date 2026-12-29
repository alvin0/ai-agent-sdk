mod admission;
use super::{Js, JsResult, Type, callback::bind_callback, iterable};

pub(super) fn invoke<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let [method, state, first] = js.read_slots(args, ["0", "1", "2"])?;
    let routes = Routes { js, state };
    let second = || js.get_static(args, "3");
    match js.text(&method).as_deref() {
        Some("create") => routes.create(first),
        Some("register") => routes.register(first, second()?),
        Some("onAdaptersUpdated") => routes.subscribe(first),
        Some("listProviders") => routes.providers(),
        Some("missing") => routes.missing(first),
        _ => Err(js.error("TypeError", "Unknown registry routes operation")),
    }
}

struct Routes<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Routes<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.state, key)
    }

    fn store(&self, method: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.call_static(&self.get("adapters")?, method, args)
    }

    fn hook(&self, method: &'static str, args: &[J::Value]) -> JsResult<J> {
        call(self.js, &self.get("hooks")?, method, args)
    }

    fn error(&self, message: J::Value, code: &str) -> JsResult<J, J::Error> {
        let js = self.js;
        let constructor = js.get_static(&self.get("hooks")?, "ModelError")?;
        Ok(js.throw(js.construct(&constructor, &[message, js.string(code)])?))
    }

    fn subscribe(&self, listener: J::Value) -> JsResult<J> {
        let js = self.js;
        let listeners = self.get("listeners")?;
        js.call_static(&listeners, "add", std::slice::from_ref(&listener))?;
        let captures = js.record_static(&[("listeners", listeners), ("listener", listener)])?;
        let released = std::cell::Cell::new(false);
        bind_callback(js, &captures, move |[state, _, _]| {
            if !released.replace(true) {
                js.call_static(
                    &js.get_static(&state, "listeners")?,
                    "delete",
                    &[js.get_static(&state, "listener")?],
                )?;
                js.set_static(&state, "listeners", &js.undefined())?;
                js.set_static(&state, "listener", &js.undefined())?;
            }
            Ok(js.undefined())
        })
    }

    fn emit(&self) -> JsResult<J> {
        let js = self.js;
        let listeners = self.get("listeners")?;
        if js.equal(&js.get_static(&listeners, "size")?, &js.number(0.0)) {
            return Ok(js.undefined());
        }
        let list = super::model_metadata::array_copy(js, listeners)?;
        for listener in js.elements(&list)? {
            if let Err(error) = js.invoke(&listener, &js.undefined(), &[]) {
                js.caught(error)?;
            }
        }
        Ok(js.undefined())
    }

    fn providers(&self) -> JsResult<J> {
        let js = self.js;
        let values = super::model_metadata::array_copy(js, self.store("values", &[])?)?;
        let copy = js.function(move |[row, _, _]| {
            let value = js.object()?;
            js.spread(&value, js.get_static(&row, "provider")?)?;
            Ok(value)
        })?;
        js.call_static(&values, "map", &[copy])
    }

    fn missing(&self, provider: J::Value) -> JsResult<J> {
        let js = self.js;
        let message = js.call_static(
            &js.string("no adapter registered for provider route \""),
            "concat",
            &[provider, js.string("\"")],
        )?;
        Err(self.error(message, "NO_ADAPTER")?)
    }
}

fn call<J: Js>(js: J, hooks: &J::Value, name: &'static str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get_static(hooks, name)?, &js.undefined(), args)
}
