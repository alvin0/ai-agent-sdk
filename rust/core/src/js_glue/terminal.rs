use super::{Js, JsResult, Type, session::freeze};
use crate::accounting::terminal::{COVERAGE_KEYS, Data, Field, Projection};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.get_static(args, "0")?;
    let hooks = js.get_static(args, "1")?;
    let data = Delivery {
        js,
        error: js.get_static(&hooks, "DeliveryDataError")?,
        object: js.global_value("Object")?,
    };
    let input = js.get_static(args, "2")?;
    let second = || js.get_static(args, "3");
    let third = || js.get_static(args, "4");
    let projection = Projection(&data);
    let operation = js.text(&operation);
    match operation.as_deref() {
        Some("prepareEvent") => data.prepare_event(&hooks, input, [second()?, third()?]),
        Some("eventBytes") => data.event_bytes(&hooks, input, false),
        Some("reusableEventBytes") => data.event_bytes(&hooks, input, true),
        Some("terminal") => data.prepare(&hooks, &input, second()?),
        Some("preparedBytes") => data.prepared_bytes(&hooks, input),
        Some("isPrepared") => js.call_static(&prepared(js, &hooks)?, "has", &[input]),
        Some("withDelivery") => data.with_delivery(&hooks, input, &second()?),
        Some("modelCall") => projection.model_call(
            &input,
            [&second()?, &third()?],
            js.numeric(&js.get_static(args, "5")?).unwrap_or(f64::NAN),
        ),
        Some("safeError") => projection.safe_error(&input),
        Some("coverage") => projection.numeric_fields(&input, COVERAGE_KEYS),
        Some("usage") => projection.usage(&input),
        Some("delivery") => projection.delivery(&input),
        Some("supportErrors") => data.support_errors(&input, &second()?, &third()?),
        _ => data.convert(operation.as_deref(), input, args),
    }
}

fn prepared<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let mut registry = js.get_static(hooks, "prepared")?;
    if js.is_undefined(&registry) {
        registry = js.new_instance("WeakMap", &[])?;
        js.set(hooks, "prepared", &registry)?;
    }
    Ok(registry)
}

struct Delivery<J: Js> {
    js: J,
    error: J::Value,
    object: J::Value,
}

impl<J: Js> Delivery<J> {
    fn prepare_event(&self, hooks: &J::Value, input: J::Value, [resource, mut content]: [J::Value; 2]) -> JsResult<J> {
        let js = self.js;
        self.normalized(|| {
            if js.is_undefined(&content) {
                content = js.string("none");
            }
            if !js.truthy(&js.call_static(hooks, "isRuntimeResource", std::slice::from_ref(&resource))?)
                || !matches!(js.text(&content).as_deref(), Some("none" | "metadata"))
            {
                return Err(self.invalid());
            }
            let registry = prepared(js, hooks)?;
            let prior = js.call_static(&registry, "get", std::slice::from_ref(&input))?;
            if !js.is_undefined(&prior)
                && js.equal(&js.get_static(&prior, "resource")?, &resource)
                && js.equal(&js.get_static(&prior, "content")?, &content)
            {
                return Ok(input);
            }
            let stable = js.call_static(hooks, "hasStableDeliveryPrivacy", &[input.clone(), content.clone()])?;
            let safe = if js.truthy(&stable) {
                input
            } else {
                let options = js.record_static(&[
                    ("content", content.clone()),
                    ("redactors", js.array(&[])?),
                    ("includeErrorStacks", js.boolean(false)),
                ])?;
                js.call_static(hooks, "sanitizeObservationEvent", &[input, options])?
            };
            let event = js.object()?;
            js.spread(&event, safe)?;
            js.set_static(&event, "resource", &resource)?;
            let event = js.freeze_object(event)?;
            let default_serialization = js.call_static(hooks, "usesDefaultEventSerializer", &[])?;
            let size = self.bytes(&event)?;
            if size > crate::observation::constants::MAX_EVENT_BYTES as f64 {
                return Err(self.invalid());
            }
            let state = js.record_static(&[
                ("resource", resource),
                ("content", content),
                ("bytes", js.number(size)),
                ("defaultSerialization", default_serialization),
            ])?;
            js.call_static(&registry, "set", &[event.clone(), state])?;
            Ok(event)
        })
    }

    fn event_bytes(&self, hooks: &J::Value, input: J::Value, reusable: bool) -> JsResult<J> {
        let js = self.js;
        let state = js.call_static(&prepared(js, hooks)?, "get", &[input])?;
        if js.is_undefined(&state) {
            return if reusable {
                Ok(js.undefined())
            } else {
                Err(self.invalid())
            };
        }
        if reusable
            && (!js.truthy(&js.get_static(&state, "defaultSerialization")?)
                || !js.truthy(&js.call_static(hooks, "usesDefaultEventSerializer", &[])?))
        {
            return Ok(js.undefined());
        }
        js.get_static(&state, "bytes")
    }

    fn prepare(&self, hooks: &J::Value, input: &J::Value, mut sources: J::Value) -> JsResult<J> {
        let js = self.js;
        self.normalized(|| {
            if js.is_undefined(&sources) {
                sources = js.array(&[])?;
            }
            let (record, bytes) = match self.project_packet(hooks, input, &sources)? {
                Some(result) => result,
                None => Projection(self).terminal(input, &sources)?,
            };
            js.call_static(&prepared(js, hooks)?, "set", &[record.clone(), js.number(bytes)])?;
            Ok(record)
        })
    }

    fn project_packet(
        &self,
        hooks: &J::Value,
        input: &J::Value,
        sources: &J::Value,
    ) -> JsResult<J, Option<(J::Value, f64)>> {
        use crate::accounting::terminal::prepare_terminal;
        let js = self.js;
        // The source array can also occur inside the report. Snapshot the two roots independently.
        let packet = |value: &J::Value| -> JsResult<J, Option<serde_json::Value>> {
            let raw = js.call_static(hooks, "observationPacket", std::slice::from_ref(value))?;
            Ok(js.text(&raw).and_then(|text| serde_json::from_str(&text).ok()))
        };
        let Some(report) = packet(input)? else { return Ok(None) };
        let Some(sources) = packet(sources)? else {
            return Ok(None);
        };
        let Ok((record, bytes)) = prepare_terminal(&report, &sources) else {
            return Ok(None);
        };
        let value = js.parse(js.string(&record.to_string()))?;
        Ok(Some((js.call_static(hooks, "deepFreeze", &[value])?, bytes)))
    }

    fn prepared_bytes(&self, hooks: &J::Value, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let value = js.call_static(&prepared(js, hooks)?, "get", &[input])?;
        if js.is_undefined(&value) {
            Err(self.invalid())
        } else {
            Ok(value)
        }
    }

    fn with_delivery(&self, hooks: &J::Value, record: J::Value, delivery: &J::Value) -> JsResult<J> {
        let js = self.js;
        let registered = js.call_static(&prepared(js, hooks)?, "has", std::slice::from_ref(&record))?;
        if !js.truthy(&registered) {
            return Err(self.invalid());
        }
        self.normalized(|| {
            let result = js.object()?;
            js.spread(&result, record)?;
            js.set(&result, "delivery", &Projection(self).delivery(delivery)?)?;
            freeze(js, result)
        })
    }

    fn support_errors(&self, errors: &J::Value, calls: &J::Value, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let coverage = js.get_static(options, "usageCoverage")?;
        let billed = js.get_static(options, "possiblyBilled")?;
        let limit = js.numeric(&js.get_static(options, "limit")?).unwrap_or(f64::NAN);
        Projection(self).project_errors(js.elements(errors)?, &js.elements(calls)?, (&coverage, &billed, limit))
    }

    fn convert(&self, operation: Option<&str>, input: J::Value, args: &J::Value) -> JsResult<J> {
        let js = self.js;
        let p = Projection(self);
        let second = || js.get_static(args, "3");
        match operation {
            Some("count") => p.validate(Field::Count, input),
            Some("duration") => p.validate(Field::Duration, input),
            Some("flag") => p.validate(Field::Flag, input),
            Some("identity") => p.validate(Field::Identity, input),
            Some("timestamp") => p.validate(Field::Timestamp, input),
            Some("safeCode") => Ok(p.code(&input)),
            Some("bytes") => self.bytes(&input).map(|bytes| js.number(bytes)),
            Some("choice") => {
                let included = js.call_static(&second()?, "includes", std::slice::from_ref(&input))?;
                if js.truthy(&included) {
                    Ok(input)
                } else {
                    Err(self.invalid())
                }
            }
            Some("numericFields") => self.dynamic_counts(&input, &second()?),
            Some("optional") => {
                let key = second()?;
                let key = js.text(&key).ok_or_else(|| self.invalid())?;
                let value = self.own(&input, &key, false)?;
                if js.is_undefined(&value) {
                    js.object()
                } else {
                    let value = js.invoke(&js.get_static(args, "4")?, &js.undefined(), &[value])?;
                    js.record(&[(&key, value)])
                }
            }
            _ => Err(js.error("TypeError", "Unknown terminal accounting operation")),
        }
    }

    fn dynamic_counts(&self, input: &J::Value, keys: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.object(input)?;
        let p = Projection(self);
        let mut fields = Vec::new();
        for key in js.elements(keys)? {
            let key = js.text(&key).ok_or_else(|| self.invalid())?;
            let value = self.own(input, &key, true)?;
            fields.push((key, p.validate(Field::Count, value)?));
        }
        self.record(
            fields
                .iter()
                .map(|(key, value)| (key.as_str(), value.clone()))
                .collect(),
        )
    }

    fn normalized(&self, action: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
        match action() {
            Ok(value) => Ok(value),
            Err(error) => {
                self.js.caught(error)?;
                Err(self.invalid())
            }
        }
    }
}

impl<J: Js> Data for &Delivery<J> {
    type Value = J::Value;
    type Error = J::Error;

    fn invalid(self) -> J::Error {
        match self.js.construct(&self.error, &[]) {
            Ok(value) => self.js.throw(value),
            Err(error) => error,
        }
    }

    fn invalid_text(self) -> J::Error {
        self.js.error("TypeError", "Invalid bounded composition text")
    }

    fn object(self, value: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if js.type_of(value) != Type::Object || js.is_array(value)? {
            return Err(js.error("TypeError", "Expected a composition data object"));
        }
        Ok(())
    }

    fn own(self, value: &J::Value, key: &str, required: bool) -> JsResult<J> {
        let js = self.js;
        let descriptor = js.call_static(
            &self.object,
            "getOwnPropertyDescriptor",
            &[value.clone(), js.string(key)],
        )?;
        if js.is_undefined(&descriptor) {
            return if required {
                Err(js.error("TypeError", "Required composition data field is absent"))
            } else {
                Ok(js.undefined())
            };
        }
        if !js.has(&descriptor, "value")? {
            return Err(js.error("TypeError", "Composition metadata must not use accessors"));
        }
        js.get_static(&descriptor, "value")
    }

    fn get(self, value: &J::Value, key: &str) -> JsResult<J> {
        self.js.get(value, key)
    }

    fn values(self, value: &J::Value, limit: u32) -> JsResult<J, Vec<J::Value>> {
        let js = self.js;
        if !js.is_array(value)? {
            return Err(js.error("TypeError", "Expected a composition data array"));
        }
        let length = self.own(value, "length", true)?;
        let length = js
            .numeric(&length)
            .filter(|&n| n.fract() == 0.0 && (0.0..=f64::from(limit)).contains(&n))
            .ok_or_else(|| js.error("TypeError", "Composition array exceeds its bound"))?;
        (0..limit)
            .take_while(|index| f64::from(*index) < length)
            .map(|index| self.own(value, &index.to_string(), true))
            .collect()
    }

    fn loose_values(self, value: &J::Value) -> JsResult<J, Vec<J::Value>> {
        self.js.elements(value)
    }

    fn record(self, fields: Vec<(&str, J::Value)>) -> JsResult<J> {
        self.js.call_static(&self.object, "freeze", &[self.js.record(&fields)?])
    }

    fn array(self, values: Vec<J::Value>) -> JsResult<J> {
        self.js.call_static(&self.object, "freeze", &[self.js.array(&values)?])
    }

    fn undefined(self, value: &J::Value) -> bool {
        self.js.is_undefined(value)
    }
    fn nullish(self, value: &J::Value) -> bool {
        self.js.nullish(value)
    }
    fn equal(self, left: &J::Value, right: &J::Value) -> bool {
        self.js.equal(left, right)
    }
    fn identity_key(self, value: &J::Value) -> JsResult<J, String> {
        Ok(self.js.text(&self.js.stringify(value.clone())?).unwrap_or_default())
    }
    fn string(self, text: &str) -> J::Value {
        self.js.string(text)
    }
    fn text(self, value: &J::Value) -> Option<String> {
        self.js.text(value)
    }
    fn number(self, value: &J::Value) -> Option<f64> {
        self.js.numeric(value)
    }
    fn boolean(self, value: &J::Value) -> bool {
        self.js.type_of(value) == Type::Boolean
    }
    fn bytes(self, value: &J::Value) -> JsResult<J, f64> {
        let js = self.js;
        let serialized = js.call_static(&js.global_value("JSON")?, "stringify", std::slice::from_ref(value))?;
        let length = js.text(&serialized).map_or(0, |text| text.len());
        let length = u32::try_from(length).map_err(|_| self.invalid())?;
        Ok(f64::from(length))
    }
}
