mod projection;
mod summary;

use super::{Js, JsResult};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let method = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let first = js.get(&args, "1")?;
    let second = js.get(&args, "2")?;
    let round = Round { js, hooks };
    match method.as_str() {
        "summary" => round.summary(first, second),
        "project" => round.project_decision(first, second),
        _ => Err(js.error("TypeError", "Unknown model round request command")),
    }
}

struct Round<J: Js> {
    js: J,
    hooks: J::Value,
}

impl<J: Js> Round<J> {
    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, key, args)
    }

    fn if_present(&self, target: &J::Value, key: &str, value: J::Value) -> JsResult<J, ()> {
        if !self.js.is_undefined(&value) {
            self.js.set(target, key, &value)?;
        }
        Ok(())
    }

    fn history(&self, context: &J::Value) -> JsResult<J> {
        self.js.get(&self.js.get(context, "options")?, "history")
    }

    fn at(&self, array: &J::Value, index: J::Value) -> JsResult<J> {
        let index = self.js.numeric(&index).unwrap_or_default().to_string();
        self.js.get(array, &index)
    }

    fn map_key(&self, array: &J::Value, key: &'static str) -> JsResult<J> {
        let js = self.js;
        let callback = js.function(move |[value, _, _]| js.get(&value, key))?;
        js.call(array, "map", &[callback])
    }
}
