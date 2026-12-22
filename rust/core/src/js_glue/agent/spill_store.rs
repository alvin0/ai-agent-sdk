use super::{Js, JsResult};
use crate::tool::definition::positive_safe_integer;

pub(super) fn create<J: Js>(js: J, limits: &J::Value, hooks: J::Value) -> JsResult<J> {
    let max_entries = limit(js, limits, "maxEntries", 64.0)?;
    let max_chars = limit(js, limits, "maxChars", 32_000_000.0)?;
    let state = js.record(&[
        ("maxEntries", js.number(max_entries)),
        ("maxChars", js.number(max_chars)),
        ("entries", js.new_instance("Map", &[])?),
        ("held", js.number(0.0)),
        ("counter", js.number(0.0)),
        ("hooks", hooks),
    ])?;
    let store = js.object()?;
    for name in ["save", "read", "search"] {
        let callback = js.function5(move |[state, first, second, third, _]| {
            let store = Store { js, state };
            match name {
                "save" => store.save(first, &second),
                "read" => store.read(first, &second),
                _ => store.search(first, second, &third),
            }
        })?;
        let callback = js.bind_private(&callback, &[js.undefined(), state.clone()])?;
        js.set(&store, name, &callback)?;
    }
    Ok(store)
}

fn limit<J: Js>(js: J, limits: &J::Value, key: &str, fallback: f64) -> JsResult<J, f64> {
    let value = js.get(limits, key)?;
    if js.nullish(&value) {
        return Ok(fallback);
    }
    js.numeric(&value)
        .filter(|value| positive_safe_integer(*value))
        .ok_or_else(|| {
            js.error(
                "RangeError",
                &format!("spill store {key} must be a positive safe integer"),
            )
        })
}

struct Store<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Store<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn number(&self, key: &str) -> JsResult<J, f64> {
        Ok(self.js.numeric(&self.get(key)?).unwrap_or_default())
    }

    fn set_number(&self, key: &str, value: f64) -> JsResult<J, ()> {
        self.js.set(&self.state, key, &self.js.number(value))
    }

    fn save(&self, text: J::Value, context: &J::Value) -> JsResult<J> {
        let js = self.js;
        let hooks = self.get("hooks")?;
        let count = js.call(&hooks, "characters", std::slice::from_ref(&text))?;
        let chars = js.numeric(&count).unwrap_or_default();
        self.evict(chars)?;
        let counter = self.number("counter")? + 1.0;
        self.set_number("counter", counter)?;
        let locator = js.call(
            &js.string("spill:"),
            "concat",
            &[js.get(context, "toolName")?, js.string(":"), js.number(counter)],
        )?;
        let entry = js.record(&[("text", text.clone()), ("chars", count)])?;
        js.call(&self.get("entries")?, "set", &[locator.clone(), entry])?;
        self.set_number("held", self.number("held")? + chars)?;
        let data = js.call(&js.new_instance("TextEncoder", &[])?, "encode", &[text])?;
        let retrieval = js.call(
            &js.string("Call read_tool_output with locator \""),
            "concat",
            &[
                locator.clone(),
                js.string("\" to read the rest, or with a pattern to search it."),
            ],
        )?;
        js.record(&[
            ("locator", locator),
            ("bytes", js.get(&data, "byteLength")?),
            ("retrieval", retrieval),
        ])
    }

    fn evict(&self, room: f64) -> JsResult<J, ()> {
        let js = self.js;
        let entries = self.get("entries")?;
        let max_entries = self.number("maxEntries")?;
        let max_chars = self.number("maxChars")?;
        loop {
            let size = js.numeric(&js.get(&entries, "size")?).unwrap_or_default();
            let held = self.number("held")?;
            if size == 0.0 || (size < max_entries && held + room <= max_chars) {
                return Ok(());
            }
            let keys = js.call(&entries, "keys", &[])?;
            let oldest = js.get(&js.call(&keys, "next", &[])?, "value")?;
            if js.is_undefined(&oldest) {
                return Ok(());
            }
            let entry = js.call(&entries, "get", std::slice::from_ref(&oldest))?;
            let chars = js.opt_get(&entry, "chars")?;
            self.set_number("held", held - js.numeric(&chars).unwrap_or_default())?;
            js.call(&entries, "delete", &[oldest])?;
        }
    }

    fn read(&self, locator: J::Value, range: &J::Value) -> JsResult<J> {
        let js = self.js;
        let entry = js.call(&self.get("entries")?, "get", &[locator])?;
        if js.is_undefined(&entry) {
            return Ok(entry);
        }
        let text = js.get(&entry, "text")?;
        let chars = js.get(&entry, "chars")?;
        let offset = js.get(range, "offset")?;
        let limit = js.get(range, "limit")?;
        let window = js.call(
            &self.get("hooks")?,
            "window",
            &[text.clone(), chars.clone(), js.array(&[offset, limit])?],
        )?;
        let offset = js.get(&window, "2")?;
        if js.is_undefined(&offset) {
            return Err(js.error("Error", "Rust returned an invalid tool spill window"));
        }
        let text = js.call(&text, "slice", &[js.get(&window, "0")?, js.get(&window, "1")?])?;
        js.record(&[("text", text), ("totalChars", chars), ("offset", offset)])
    }

    fn search(&self, locator: J::Value, pattern: J::Value, limit: &J::Value) -> JsResult<J> {
        let js = self.js;
        let entry = js.call(&self.get("entries")?, "get", &[locator])?;
        if js.is_undefined(&entry) {
            return Ok(entry);
        }
        let regex = js.new_instance("RegExp", &[pattern])?;
        let lines = js.call(&js.get(&entry, "text")?, "split", &[js.string("\n")])?;
        let limit = js.global_call("Number", std::slice::from_ref(limit))?;
        let limit = js.numeric(&limit).unwrap_or(f64::NAN);
        let mut found = 0.0;
        let mut selected = Vec::new();
        for (index, line) in js.elements(&lines)?.into_iter().enumerate() {
            if found >= limit || limit.is_nan() {
                break;
            }
            if js.truthy(&js.call(&regex, "test", std::slice::from_ref(&line))?) {
                selected.push(js.call(&js.string(&(index + 1).to_string()), "concat", &[js.string(": "), line])?);
                found += 1.0;
            }
        }
        js.call(&js.global_value("Object")?, "freeze", &[js.array(&selected)?])
    }
}
