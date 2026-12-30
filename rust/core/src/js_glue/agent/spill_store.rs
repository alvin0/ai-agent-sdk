use super::{Js, JsResult};
use crate::tool_output::spill::{self, MemorySpillStoreLimits, Retention};
use std::{cell::RefCell, rc::Rc};

pub(super) fn create<J: Js>(js: J, limits: &J::Value, hooks: J::Value) -> JsResult<J> {
    let defaults = MemorySpillStoreLimits::default();
    let bounds = MemorySpillStoreLimits {
        max_entries: limit(js, limits, "maxEntries", defaults.max_entries)?,
        max_chars: limit(js, limits, "maxChars", defaults.max_chars)?,
    };
    let ledger = Rc::new(RefCell::new(Retention::new(bounds)));
    let state = js.record(&[("entries", js.new_instance("Map", &[])?), ("hooks", hooks)])?;
    let store = js.object()?;
    for name in ["save", "read", "search"] {
        let retained = ledger.clone();
        let callback = js.function5(move |[state, first, second, third, _]| {
            let store = Store {
                js,
                state,
                retained: &retained,
            };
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

fn limit<J: Js>(js: J, limits: &J::Value, key: &str, fallback: u64) -> JsResult<J, u64> {
    let value = js.get(limits, key)?;
    if js.nullish(&value) {
        return Ok(fallback);
    }
    let count = js
        .numeric(&value)
        .filter(|v| *v > 0.0 && crate::accounting::is_safe_integer(*v))
        .map(|v| crate::composition::observation_counter(v, 0.0))
        .unwrap_or_default();
    MemorySpillStoreLimits::check(key, count).map_err(|message| js.error("RangeError", &message))
}

struct Store<'a, J: Js> {
    js: J,
    state: J::Value,
    retained: &'a RefCell<Retention>,
}

impl<J: Js> Store<'_, J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn save(&self, text: J::Value, context: &J::Value) -> JsResult<J> {
        let js = self.js;
        let hooks = self.get("hooks")?;
        let count = js.call(&hooks, "characters", std::slice::from_ref(&text))?;
        let total = crate::composition::observation_counter(js.numeric(&count).unwrap_or_default(), 0.0);
        let chars = u32::try_from(total).unwrap_or(u32::MAX);
        let (removed, number) = self.retained.borrow_mut().reserve(chars);
        self.release(removed)?;
        let locator = js.call(
            &js.string(spill::LOCATOR_PREFIX),
            "concat",
            &[
                js.get(context, "toolName")?,
                js.string(":"),
                js.string(&number.to_string()),
            ],
        )?;
        let entry = js.record(&[("text", text.clone()), ("chars", count)])?;
        js.call(&self.get("entries")?, "set", &[locator.clone(), entry])?;
        self.retained.borrow_mut().committed(chars);
        let data = js.call(&js.new_instance("TextEncoder", &[])?, "encode", &[text])?;
        let retrieval = js.call(
            &js.string(spill::INSTRUCTIONS),
            "concat",
            &[locator.clone(), js.string(spill::RETRIEVAL)],
        )?;
        js.record(&[
            ("locator", locator),
            ("bytes", js.get(&data, "byteLength")?),
            ("retrieval", retrieval),
        ])
    }

    fn release(&self, removed: usize) -> JsResult<J, ()> {
        let js = self.js;
        let entries = self.get("entries")?;
        for _ in 0..removed {
            let keys = js.call(&entries, "keys", &[])?;
            let oldest = js.get(&js.call(&keys, "next", &[])?, "value")?;
            js.call(&entries, "delete", &[oldest])?;
        }
        Ok(())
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
        let selected = spill::select(
            js.elements(&lines)?.into_iter(),
            limit,
            |line| Ok(js.truthy(&js.call(&regex, "test", std::slice::from_ref(line))?)),
            |prefix, line| js.call(&js.string(&prefix), "concat", &[line]),
        )?;
        js.call(&js.global_value("Object")?, "freeze", &[js.array(&selected)?])
    }
}
