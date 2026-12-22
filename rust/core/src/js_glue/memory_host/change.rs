use super::Operation;
use super::{Js, JsResult, Records, Type, bind_callback, freeze, seed_field, string_or_null};
use crate::js_glue::agent::{close_iterator, sync_iterator};

impl<J: Js> Records<J> {
    pub(super) fn change(&self, name: &'static str, fields: &[(&str, J::Value)]) -> JsResult<J> {
        self.transaction(name, self.js.record(fields)?)
    }

    pub(super) fn restore(&self, snapshot: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = js.record(&[("snapshot", snapshot)])?;
        if let Err(error) = self.transaction("memoryRestore", state.clone()) {
            let iterator = js.get(&state, "iterator")?;
            if !js.is_undefined(&iterator) {
                close_iterator(js, &iterator);
            }
            return Err(error);
        }
        Ok(js.undefined())
    }

    fn transaction(&self, operation: &'static str, state: J::Value) -> JsResult<J> {
        let js = self.js;
        let records = self.clone();
        let callback = bind_callback(js, &state, move |[state, kind, payload]| {
            records.change_effect(&state, (operation, &js.text(&kind).unwrap_or_default()), payload)
        })?;
        self.api("agentPolicy", &[js.string(operation), self.get("limits")?, callback])?;
        js.get(&state, "item")
    }

    fn change_effect(&self, state: &J::Value, (operation, kind): (&str, &str), payload: J::Value) -> JsResult<J> {
        let js = self.js;
        let source = || js.get(state, "source");
        match kind {
            "next" => self.next(state),
            "revision" => self.get("revision"),
            "lookup" => self.lookup(payload, operation == "memoryRewriteObjective"),
            "nextId" => self.capacity(Operation::NextId, &[]),
            "selectedId" => {
                let id = js.get(&source()?, "id")?;
                Ok(if js.nullish(&id) || js.type_of(&id) == Type::String {
                    id
                } else {
                    js.boolean(false)
                })
            }
            "trimContent" => js.call(&js.get(&source()?, "content")?, "trim", &[]),
            "capacity" => self.capacity(Operation::Check, &js.elements(&payload)?),
            "restoreCapacity" => self.capacity(
                Operation::Restore,
                &[js.number(-1.0), js.get(&payload, "0")?, js.get(&payload, "1")?],
            ),
            "readSelectedKind" => {
                let value = js.get(&source()?, "kind")?;
                js.set(state, "selectedKind", &value)?;
                Ok(string_or_null(js, value))
            }
            "selectedKindDisplay" => js.global_call("String", &[js.get(state, "selectedKind")?]),
            "createdAt" | "updatedAt" => Ok(string_or_null(js, js.get(&source()?, kind)?)),
            "now" => js.call(&js.new_instance("Date", &[])?, "toISOString", &[]),
            "canonicalDate" => canonical_date(js, payload),
            "freeze" => self.freeze_item(state, &payload),
            "commit" => {
                self.capacity(Operation::Commit, &js.elements(&payload)?)?;
                self.publish(state)?;
                self.revised()
            }
            "publishRestored" => self.publish(state),
            "useObjective" => store(js, state, "source", payload),
            "explicit" => store(js, &self.state, "explicit", payload),
            _ => self.other(state, kind),
        }
    }

    fn other(&self, state: &J::Value, name: &str) -> JsResult<J> {
        let js = self.js;
        match name {
            "length" => js.get(&js.get(&js.get(state, "snapshot")?, "items")?, "length"),
            "marker" => Ok(js.boolean(js.equal(
                &js.get(&js.get(state, "snapshot")?, "explicitOriginalObjective")?,
                &js.boolean(true),
            ))),
            "kinds" => {
                let kind = js.function(move |[item, _, _]| js.get(&item, "kind"))?;
                js.call(&self.items()?, "map", &[kind])
            }
            "wasExplicit" => self.get("explicit"),
            "objectiveText" => self.objective(js.get(state, "message")?),
            "nextOriginal" => self.next_original(state),
            _ => seed_field(js, &js.get(state, "source")?, name),
        }
    }

    fn lookup(&self, id: J::Value, include_content: bool) -> JsResult<J> {
        let js = self.js;
        let row = self.map("get", &[id])?;
        if js.is_undefined(&row) {
            return Ok(js.null());
        }
        let result = js.record(&[
            ("kind", js.get(&row, "kind")?),
            ("width", js.get(&js.get(&row, "content")?, "length")?),
            ("createdAt", js.get(&row, "createdAt")?),
        ])?;
        if include_content {
            js.define(&result, "content", &js.get(&row, "content")?)?;
        }
        Ok(result)
    }

    fn next(&self, state: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut iterator = js.get(state, "iterator")?;
        if js.nullish(&iterator) {
            iterator = sync_iterator(js, &js.get(&js.get(state, "snapshot")?, "items")?)?;
            js.set(state, "iterator", &iterator)?;
        }
        let item = js.call(&iterator, "next", &[])?;
        if js.truthy(&js.get(&item, "done")?) {
            return Ok(js.boolean(false));
        }
        let value = js.get(&item, "value")?;
        if js.equal(&value, &js.null()) {
            return Ok(js.boolean(false));
        }
        js.set(state, "source", &value)?;
        Ok(js.boolean(true))
    }

    fn freeze_item(&self, state: &J::Value, row: &J::Value) -> JsResult<J> {
        let js = self.js;
        let item = js.record(&[
            ("id", js.get(row, "id")?),
            ("kind", js.get(state, "selectedKind")?),
            ("content", js.get(row, "content")?),
            ("createdAt", js.get(row, "createdAt")?),
            ("updatedAt", js.get(row, "updatedAt")?),
        ])?;
        store(js, state, "item", freeze(js, item)?)
    }

    fn publish(&self, state: &J::Value) -> JsResult<J> {
        let js = self.js;
        let item = js.get(state, "item")?;
        self.map("set", &[js.get(&item, "id")?, item])?;
        Ok(js.undefined())
    }
}

fn canonical_date<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let parsed = js.call(&js.global_value("Date")?, "parse", &[value])?;
    if js.numeric(&parsed).is_some_and(f64::is_finite) {
        match js
            .new_instance("Date", &[parsed])
            .and_then(|date| js.call(&date, "toISOString", &[]))
        {
            Ok(result) => return Ok(result),
            Err(error) => {
                js.caught(error)?;
            }
        }
    }
    Ok(js.undefined())
}

fn store<J: Js>(js: J, state: &J::Value, key: &str, value: J::Value) -> JsResult<J> {
    js.set(state, key, &value)?;
    Ok(js.undefined())
}
