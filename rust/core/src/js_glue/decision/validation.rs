use super::{Decision, Js, JsResult, Type, default};

const MAX_NODES: usize = 100_000;

impl<J: Js> Decision<J> {
    pub(super) fn snapshot_json(&self, value: J::Value, max: J::Value) -> JsResult<J> {
        let js = self.js;
        let copy = if self.contains("snapshots", &value)? {
            value
        } else {
            self.copy_json(value, &js.new_instance("Set", &[])?, (&mut 0, 0))?
        };
        let max = default(js, max, || js.number(2_097_152.0));
        self.policy("json", js.array(&[copy.clone(), max])?)?;
        self.mark_object("snapshots", &copy)?;
        Ok(copy)
    }

    fn copy_json(&self, value: J::Value, seen: &J::Value, (nodes, depth): (&mut usize, usize)) -> JsResult<J> {
        let js = self.js;
        *nodes += 1;
        if *nodes > MAX_NODES || depth > 64 {
            return Err(self.error("Decision JSON exceeds structural limits", "INVALID_REQUEST"));
        }
        if matches!(js.type_of(&value), Type::Null | Type::String | Type::Boolean)
            || js.numeric(&value).is_some_and(f64::is_finite)
        {
            return Ok(value);
        }
        if js.type_of(&value) != Type::Object || js.truthy(&js.call(seen, "has", std::slice::from_ref(&value))?) {
            return Err(self.error("Decision input must be finite, acyclic JSON", "INVALID_REQUEST"));
        }
        js.call(seen, "add", std::slice::from_ref(&value))?;
        let object = js.global_value("Object")?;
        let descriptors = js.call(&object, "getOwnPropertyDescriptors", std::slice::from_ref(&value))?;
        let symbols = js.call(&object, "getOwnPropertySymbols", std::slice::from_ref(&value))?;
        let has_symbols = js.truthy(&js.get(&symbols, "length")?);
        let parts = CopyParts {
            object,
            value: &value,
            descriptors,
            has_symbols,
        };
        let result = if js.is_array(&value)? {
            self.copy_array(parts, seen, (nodes, depth))?
        } else {
            self.copy_record(parts, seen, (nodes, depth))?
        };
        let frozen = self.freeze(result)?;
        js.call(seen, "delete", &[value])?;
        Ok(frozen)
    }

    fn copy_array(&self, parts: CopyParts<'_, J>, seen: &J::Value, (nodes, depth): (&mut usize, usize)) -> JsResult<J> {
        let js = self.js;
        let length = js.numeric(&js.get(parts.value, "length")?).unwrap_or_default();
        if length > 100_000.0 - f64::from(u32::try_from(*nodes).unwrap_or(u32::MAX)) {
            return Err(self.error("Decision JSON exceeds structural limits", "INVALID_REQUEST"));
        }
        let keys = js.call(&parts.object, "keys", std::slice::from_ref(&parts.descriptors))?;
        if parts.has_symbols || js.numeric(&js.get(&keys, "length")?) != Some(length + 1.0) {
            return Err(self.error(
                "Decision arrays must contain only indexed data properties",
                "INVALID_REQUEST",
            ));
        }
        let (data, values) = self.descriptor_rows(parts.descriptors, *nodes, js.number(length))?;
        let mut items = Vec::with_capacity(values.len());
        for (flag, value) in data.into_iter().zip(values) {
            if flag == 0 {
                return Err(self.error(
                    "Decision arrays must contain enumerable indexed data properties",
                    "INVALID_REQUEST",
                ));
            }
            items.push(self.copy_json(value, seen, (nodes, depth + 1))?);
        }
        js.array(&items)
    }

    fn copy_record(
        &self,
        parts: CopyParts<'_, J>,
        seen: &J::Value,
        (nodes, depth): (&mut usize, usize),
    ) -> JsResult<J> {
        let js = self.js;
        let prototype = js.call(&parts.object, "getPrototypeOf", std::slice::from_ref(parts.value))?;
        if !js.equal(&prototype, &js.null()) && !js.equal(&prototype, &js.get(&parts.object, "prototype")?) {
            return Err(self.error("Decision JSON must be an object", "INVALID_REQUEST"));
        }
        let (data, entries) = self.descriptor_rows(parts.descriptors, *nodes, js.undefined())?;
        let mut result = Vec::with_capacity(entries.len());
        for (flag, entry) in data.into_iter().zip(entries) {
            if flag == 0 {
                return Err(self.error(
                    "Decision JSON must contain enumerable data properties",
                    "INVALID_REQUEST",
                ));
            }
            result.push(js.array(&[
                js.get_object_static(&entry, "0")?,
                self.copy_json(js.get_object_static(&entry, "1")?, seen, (nodes, depth + 1))?,
            ])?);
        }
        if parts.has_symbols {
            return Err(self.error("Decision JSON cannot contain symbol keys", "INVALID_REQUEST"));
        }
        js.call(&parts.object, "fromEntries", &[js.array(&result)?])
    }

    fn descriptor_rows(
        &self,
        descriptors: J::Value,
        visited: usize,
        length: J::Value,
    ) -> JsResult<J, (Vec<u8>, Vec<J::Value>)> {
        let js = self.js;
        // Include the first entry beyond the budget so validation reports the same error.
        let remaining = u32::try_from(MAX_NODES.saturating_sub(visited) + 1).unwrap_or_default();
        let rows = self.hook(
            "descriptorRows",
            &[descriptors, js.number(f64::from(remaining)), length],
        )?;
        let data = js.copy_bytes(&js.get_object_static(&rows, "0")?)?;
        let values = js.elements(&js.get_object_static(&rows, "1")?)?;
        Ok((data, values))
    }

    pub(super) fn freeze_json(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.type_of(&value) == Type::Object && !self.contains("snapshots", &value)? {
            let values = js.call(&js.global_value("Object")?, "values", std::slice::from_ref(&value))?;
            for child in js.elements(&values)? {
                self.freeze_json(child)?;
            }
            self.freeze(value.clone())?;
            self.mark_object("snapshots", &value)?;
        }
        Ok(value)
    }

    pub(super) fn snapshot_model(&self, value: J::Value) -> JsResult<J> {
        let info = self.snapshot_json(value, self.js.undefined()).map_err(|error| {
            let _ = self.js.caught(error);
            self.error("Decision adapter returned invalid model metadata", "MALFORMED_RESPONSE")
        })?;
        self.policy("metadata", info.clone())?;
        Ok(info)
    }

    pub(super) fn snapshot_input(&self, input: J::Value, capabilities: J::Value) -> JsResult<J> {
        let js = self.js;
        let capabilities = if js.is_undefined(&capabilities) {
            js.object()?
        } else {
            capabilities
        };
        let known = self.contains("inputs", &input)?;
        if known {
            let keys = js.call(&js.global_value("Object")?, "keys", std::slice::from_ref(&capabilities))?;
            if !js.truthy(&js.get(&keys, "length")?) {
                return Ok(input);
            }
        }
        let signal = js.get(&input, "signal")?;
        let timeout = js.get(&input, "timeoutMs")?;
        if !js.is_undefined(&timeout) {
            self.timeout("decision", timeout.clone(), false)?;
        }
        let captured = js.get(&input, "questions")?;
        let questions = if self.contains("questions", &captured)? {
            js.get(&input, "questions")?
        } else {
            self.snapshot_json(js.get(&input, "questions")?, js.undefined())?
        };
        let state = self.snapshot_json(js.get(&input, "state")?, js.undefined())?;
        self.policy(
            "input",
            js.record(&[
                ("questions", questions.clone()),
                ("state", state.clone()),
                ("timeoutMs", timeout.clone()),
                ("capabilities", capabilities),
            ])?,
        )?;
        if known {
            return Ok(input);
        }
        self.mark("questions", &questions)?;
        let captured = js.record(&[("state", state), ("questions", questions)])?;
        for (key, value) in [("signal", signal), ("timeoutMs", timeout)] {
            if !js.is_undefined(&value) {
                js.define(&captured, key, &value)?;
            }
        }
        self.freeze(captured.clone())?;
        self.mark("inputs", &captured)?;
        Ok(captured)
    }

    pub(super) fn bind_input(&self, input: J::Value, fields: J::Value) -> JsResult<J> {
        let js = self.js;
        let captured = js.object()?;
        js.spread(&captured, self.snapshot_input(input, js.undefined())?)?;
        js.spread(&captured, fields)?;
        self.freeze(captured.clone())?;
        self.mark("inputs", &captured)?;
        Ok(captured)
    }

    pub(super) fn validate_result(
        &self,
        value: J::Value,
        questions: J::Value,
        (options, adapter): (J::Value, bool),
    ) -> JsResult<J> {
        let js = self.js;
        let cached = if js.type_of(&value) == Type::Object && self.contains("questions", &questions)? {
            js.call(&js.get(&self.api, "results")?, "get", std::slice::from_ref(&value))?
        } else {
            js.undefined()
        };
        let matches = !js.is_undefined(&cached) && js.equal(&js.get(&cached, "questions")?, &questions);
        if matches && adapter {
            return Ok(value);
        }
        let precision = if js.is_undefined(&options) {
            js.undefined()
        } else {
            js.get(&options, "probabilityPrecision")?
        };
        if matches && js.equal(&js.get(&cached, "probabilityPrecision")?, &precision) {
            return Ok(value);
        }
        let captured = self.snapshot_json(value, js.undefined()).map_err(|error| {
            let _ = js.caught(error);
            self.error("Decision response is not bounded JSON", "MALFORMED_RESPONSE")
        })?;
        let hundredths = js.equal(&precision, &js.string("hundredths"));
        self.policy(
            "result",
            js.array(&[captured.clone(), questions.clone(), js.boolean(hundredths)])?,
        )?;
        let precision = if js.is_undefined(&options) {
            js.undefined()
        } else {
            js.get(&options, "probabilityPrecision")?
        };
        self.adopt_result(captured, questions, precision)
    }

    pub(super) fn adopt_result(&self, value: J::Value, questions: J::Value, precision: J::Value) -> JsResult<J> {
        let js = self.js;
        let entry = js.record(&[("questions", questions), ("probabilityPrecision", precision)])?;
        js.call(&js.get(&self.api, "results")?, "set", &[value.clone(), entry])?;
        self.freeze_json(value)
    }

    fn contains(&self, key: &str, value: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        Ok(js.truthy(&js.call(&js.get(&self.api, key)?, "has", std::slice::from_ref(value))?))
    }

    fn mark_object(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        if self.js.type_of(value) == Type::Object {
            self.mark(key, value)?;
        }
        Ok(())
    }

    fn mark(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        js.call(&js.get(&self.api, key)?, "add", std::slice::from_ref(value))?;
        Ok(())
    }
}

struct CopyParts<'a, J: Js> {
    object: J::Value,
    value: &'a J::Value,
    descriptors: J::Value,
    has_symbols: bool,
}
