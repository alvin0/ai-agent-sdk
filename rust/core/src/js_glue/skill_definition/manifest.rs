use serde_json::Value;

use super::{Definition, unexpected};
use crate::js_glue::{Js, JsResult, Type};

impl<J: Js> Definition<J> {
    pub(super) fn manifest(&self, input: &J::Value, resources: &J::Value) -> JsResult<J> {
        let js = self.js;
        let resources = self.entries(resources.clone())?;
        let declared = js.get_static(input, "resourceManifest")?;
        let declared = self.default(declared, || js.array(&[]))?;
        let iterator = self.iterator(&declared)?;
        let mut state = Manifest {
            iterator,
            declared: Vec::new(),
            current: js.undefined(),
            close: false,
        };
        let embedded = self.embedded(&resources)?;
        let paths = Value::Array(embedded.iter().map(|row| Value::String(row.path.clone())).collect());
        let rows = self.policy("manifest", &paths, |effect, payload| match effect {
            "nextDeclared" => state.next(self, input, payload == true),
            "skillId" => self.encode(js.get_static(input, "id")?),
            "sort" => self.order(&payload, &state.declared, &resources),
            _ => Err(unexpected(js, effect)),
        });
        let rows = match rows {
            Ok(rows) => rows,
            Err(error) => {
                if state.close {
                    self.close_iterator(&state.iterator);
                }
                return Err(error);
            }
        };
        let published = if embedded.is_empty() {
            Vec::new()
        } else {
            js.elements(&self.decode(serde_json::json!(embedded))?)?
        };
        let mut result = Vec::new();
        for row in rows.as_array().into_iter().flatten() {
            let (embedded, entry) = self.manifest_row(row, &state.declared, &published)?;
            result.push(if embedded {
                self.freeze(entry.clone())?
            } else {
                entry.clone()
            });
        }
        js.array(&result)
    }

    fn embedded(&self, entries: &[J::Value]) -> JsResult<J, Vec<crate::skill::sdk::ResourceSummary>> {
        let js = self.js;
        if entries.is_empty() {
            return Ok(Vec::new());
        }
        let mut fields = Vec::with_capacity(entries.len());
        for entry in entries {
            let path = js.get_static(entry, "0")?;
            let length = js.get_static(&js.get_static(entry, "1")?, "length")?;
            fields.push(js.array(&[path, length])?);
        }
        let facts: Vec<(String, u64)> = serde_json::from_value(self.encode(js.array(&fields)?)?)
            .map_err(|error| js.error("TypeError", &error.to_string()))?;
        Ok(facts
            .into_iter()
            .map(|(path, len)| crate::skill::sdk::ResourceSummary::embedded(path, len))
            .collect())
    }

    pub(super) fn validate_declared(&self, source: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let iterator = self.iterator(&js.get_static(source, "resourceManifest")?)?;
        let next = js.get_static(&iterator, "next")?;
        loop {
            let row = js.invoke(&next, &iterator, &[])?;
            if !matches!(js.type_of(&row), Type::Object | Type::Function) {
                return Err(js.error("TypeError", "Iterator result is not an object"));
            }
            if js.truthy(&js.get_static(&row, "done")?) {
                return Ok(());
            }
            let resource = js.get_static(&row, "value")?;
            let result = js
                .get_static(source, "id")
                .and_then(|id| self.check_summary(&resource, id));
            if let Err(error) = result {
                self.close_iterator(&iterator);
                return Err(error);
            }
        }
    }

    fn iterator(&self, value: &J::Value) -> JsResult<J> {
        let js = self.js;
        let symbol = js.get_static(&js.global_value("Symbol")?, "iterator")?;
        let boxed = js.global_call("Object", std::slice::from_ref(value))?;
        let method = js.call_static(&js.global_value("Reflect")?, "get", &[boxed, symbol, value.clone()])?;
        let iterator = js.invoke(&method, value, &[])?;
        if matches!(js.type_of(&iterator), Type::Object | Type::Function) {
            Ok(iterator)
        } else {
            Err(js.error("TypeError", "Iterator result is not an object"))
        }
    }

    fn close_iterator(&self, iterator: &J::Value) {
        let js = self.js;
        if let Err(error) = js.opt_call(iterator, "return", &[]) {
            let _ = js.caught(error);
        }
    }

    fn manifest_row<'a>(
        &self,
        row: &Value,
        declared: &'a [J::Value],
        resources: &'a [J::Value],
    ) -> JsResult<J, (bool, &'a J::Value)> {
        let embedded = row.get(0) == Some(&Value::Bool(true));
        let index = row
            .get(1)
            .and_then(Value::as_u64)
            .and_then(|value| usize::try_from(value).ok());
        let list = if embedded { resources } else { declared };
        let entry = index
            .and_then(|index| list.get(index))
            .ok_or_else(|| self.js.error("TypeError", "Invalid resource index"))?;
        Ok((embedded, entry))
    }

    fn order(&self, rows: &Value, declared: &[J::Value], resources: &[J::Value]) -> JsResult<J, Value> {
        let js = self.js;
        let mut values = Vec::new();
        for (index, row) in rows.as_array().into_iter().flatten().enumerate() {
            let (embedded, entry) = self.manifest_row(row, declared, resources)?;
            let path = js.get_static(entry, if embedded { "0" } else { "path" })?;
            values.push(js.record(&[
                ("index", js.number(f64::from(u32::try_from(index).unwrap_or(u32::MAX)))),
                ("path", path),
            ])?);
        }
        let compare = js.function(move |[left, right, _]| {
            let left = js.get_static(&left, "path")?;
            let compare = js.get_static(&left, "localeCompare")?;
            js.invoke(&compare, &left, &[js.get_static(&right, "path")?])
        })?;
        let sorted = js.call_static(&js.array(&values)?, "sort", &[compare])?;
        let mut indexes = Vec::new();
        for row in js.elements(&sorted)? {
            indexes.push(js.get_static(&row, "index")?);
        }
        self.encode(js.array(&indexes)?)
    }
}

struct Manifest<J: Js> {
    iterator: J::Value,
    declared: Vec<J::Value>,
    current: J::Value,
    close: bool,
}

impl<J: Js> Manifest<J> {
    fn next(&mut self, glue: &Definition<J>, input: &J::Value, accept: bool) -> JsResult<J, Value> {
        let js = glue.js;
        if accept {
            let entry = js.object()?;
            js.spread(&entry, self.current.clone())?;
            self.declared.push(glue.freeze(entry)?);
        }
        self.close = false;
        let next = js.call_static(&self.iterator, "next", &[])?;
        if js.truthy(&js.get_static(&next, "done")?) {
            return Ok(Value::Null);
        }
        self.close = true;
        self.current = js.get_static(&next, "value")?;
        glue.check_summary(&self.current, js.get_static(input, "id")?)?;
        glue.encode(js.get_static(&self.current, "path")?)
    }
}
