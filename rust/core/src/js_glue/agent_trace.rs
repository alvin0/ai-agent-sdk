use super::{Js, JsResult, agent, handles::Handles, leaf_effect::json_number, sync_policy};
use serde_json::{Value, json};

pub(super) fn project<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let mut trace = Trace {
        js,
        iterator: agent::sync_iterator(js, &js.get(args, "0")?)?,
        keys: Handles::new(js)?,
        values: Vec::new(),
        rows: Vec::new(),
        roots: js.array(&[])?,
        event: js.undefined(),
        close_on_error: false,
    };
    if let Err(error) = sync_policy::agent(js, "traceTree", &Value::Null, |kind, input| trace.effect(kind, input)) {
        if trace.close_on_error {
            agent::close_iterator(js, &trace.iterator);
        }
        return Err(error);
    }
    let cloned = js.global_call("structuredClone", &[trace.roots])?;
    js.invoke(&js.get(args, "1")?, &js.undefined(), &[cloned])
}

struct Trace<J: Js> {
    js: J,
    iterator: J::Value,
    keys: Handles<J>,
    values: Vec<J::Value>,
    rows: Vec<J::Value>,
    roots: J::Value,
    event: J::Value,
    close_on_error: bool,
}

impl<J: Js> Trace<J> {
    fn hold(&mut self, value: J::Value) -> Value {
        let index = self.values.len();
        self.values.push(value);
        json!(index)
    }

    fn value(&self, index: &Value) -> J::Value {
        index
            .as_u64()
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| self.values.get(index))
            .cloned()
            .unwrap_or_else(|| self.js.undefined())
    }

    fn row(&self, id: &Value) -> Option<&J::Value> {
        id.as_u64()
            .and_then(|id| usize::try_from(id).ok())
            .and_then(|id| id.checked_sub(1))
            .and_then(|index| self.rows.get(index))
    }

    fn effect(&mut self, kind: &str, input: Value) -> JsResult<J, Value> {
        let js = self.js;
        match kind {
            "next" => return self.next(),
            "readStart" => return self.read_start(),
            "readEndField" => {
                let value = sync_policy::at(js, &self.event, input)?;
                return Ok(self.hold(value));
            }
            "readEndOptional" => return self.optional(input),
            "open" => self.open(&input)?,
            "date" => {
                let time = js.call_static(&js.global_value("Date")?, "parse", &[self.value(&input)])?;
                return Ok(js.numeric(&time).map_or(Value::Null, json_number));
            }
            "assign" => {
                let row = self.require_row(sync_policy::slot(&input, 0))?;
                let key = sync_policy::slot(&input, 1).as_str().unwrap_or_default();
                js.set(row, key, &self.value(sync_policy::slot(&input, 2)))?;
            }
            "duration" => {
                let row = self.require_row(sync_policy::slot(&input, 0))?;
                js.set_static(
                    row,
                    "durationMs",
                    &sync_policy::decode(js, sync_policy::slot(&input, 1).clone())?,
                )?;
            }
            _ => {}
        }
        Ok(Value::Null)
    }

    fn require_row(&self, id: &Value) -> JsResult<J, &J::Value> {
        self.row(id)
            .ok_or_else(|| self.js.error("Error", "Trace effect targeted an unknown row"))
    }

    fn next(&mut self) -> JsResult<J, Value> {
        let js = self.js;
        self.close_on_error = false;
        let next = js.call_static(&self.iterator, "next", &[])?;
        if js.truthy(&js.get_static(&next, "done")?) {
            return Ok(Value::Null);
        }
        self.event = js.get_static(&next, "value")?;
        self.close_on_error = true;
        if js.equal(&js.get_static(&self.event, "type")?, &js.string("span-start")) {
            return Ok(json!({"start": true}));
        }
        let id = js.get_static(&js.get_static(&self.event, "trace")?, "spanId")?;
        Ok(json!({"id": self.keys.put(id)?}))
    }

    fn read_start(&mut self) -> JsResult<J, Value> {
        let js = self.js;
        let trace = |key| js.get_static(&js.get_static(&self.event, "trace")?, key);
        let trace_id = trace("traceId")?;
        let span = trace("spanId")?;
        let parent = trace("parentSpanId")?;
        let mut start = json!({
            "traceId": self.hold(trace_id),
            "spanId": self.hold(span.clone()),
            "parentSpanId": self.hold(parent.clone()),
        });
        for field in ["name", "kind", "at"] {
            let value = js.get_static(&self.event, field)?;
            crate::provider_http::put(&mut start, field, self.hold(value));
        }
        for field in ["attributes", "input"] {
            let value = self.optional(json!(field))?;
            if !value.is_null() {
                crate::provider_http::put(&mut start, field, value);
            }
        }
        crate::provider_http::put(&mut start, "id", self.keys.put(span)?);
        let parent = if js.equal(&parent, &js.null()) {
            Value::Null
        } else {
            self.keys.put(parent)?
        };
        crate::provider_http::put(&mut start, "parent", parent);
        Ok(start)
    }

    fn optional(&mut self, key: Value) -> JsResult<J, Value> {
        let js = self.js;
        if js.is_undefined(&sync_policy::at(js, &self.event, key.clone())?) {
            return Ok(Value::Null);
        }
        let value = sync_policy::at(js, &self.event, key)?;
        Ok(self.hold(value))
    }

    fn open(&mut self, input: &Value) -> JsResult<J, ()> {
        let js = self.js;
        let row = js.object()?;
        for field in input.get("fields").and_then(Value::as_array).into_iter().flatten() {
            let key = sync_policy::slot(field, 0).as_str().unwrap_or_default();
            js.set(&row, key, &self.value(sync_policy::slot(field, 1)))?;
            if key == "startedAt" {
                js.set_static(&row, "durationMs", &js.null())?;
                js.set_static(
                    &row,
                    "status",
                    &sync_policy::decode(js, input.get("status").cloned().unwrap_or_default())?,
                )?;
            }
        }
        let children = js.array(&[])?;
        js.set_static(&row, "children", &children)?;
        self.rows.push(row.clone());
        let parent = input.get("parent").and_then(|parent| self.row(parent));
        let destination = match parent {
            Some(parent) => js.get_static(parent, "children")?,
            None => self.roots.clone(),
        };
        js.call_static(&destination, "push", &[row])?;
        Ok(())
    }
}
