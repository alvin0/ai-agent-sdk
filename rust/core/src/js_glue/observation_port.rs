use super::{
    Js, JsResult, Type,
    sync_policy::{decode, encode},
};
use crate::io::bridge::sync_policy::Fault;
use serde_json::Value;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.get(args, "0")?;
    let port = Port {
        js,
        api: js.get(args, "1")?,
    };
    let value = js.get(args, "2")?;
    match js.text(&action).as_deref() {
        Some("receipt") => port.receipt(value, js.get(args, "3")?),
        Some("coreSpan") => port.publish_span(value, true),
        Some("snapshot") => port.snapshot(value),
        Some("valid") => Ok(js.boolean(!js.is_undefined(&port.snapshot(value)?))),
        Some("disabledSummary") => {
            port.deep_freeze(port.policy("disabledDelivery", Value::Null, |_, _| Ok(Value::Null))?)
        }
        Some("capture") => port.disabled_receipt(value),
        Some("checkpoint") => js.call(
            &js.global_value("Promise")?,
            "resolve",
            &[port.disabled_receipt(value)?],
        ),
        _ => Err(js.error("TypeError", "Unknown observation port operation")),
    }
}

#[derive(Clone)]
pub(super) struct Port<J: Js> {
    pub(super) js: J,
    pub(super) api: J::Value,
}

impl<J: Js> Port<J> {
    fn call(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.api, name, args)
    }

    fn policy(&self, name: &str, data: Value, effect: impl FnMut(&str, Value) -> JsResult<J, Value>) -> JsResult<J> {
        decode(self.js, self.facts(name, data, effect)?)
    }

    fn facts(
        &self,
        name: &str,
        data: Value,
        mut effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
    ) -> JsResult<J, Value> {
        let js = self.js;
        let mut intercepted = None;
        let result = crate::observation::dispatch(name, &data, &mut |kind, payload| {
            effect(kind, payload).map_err(|error| {
                intercepted = Some(error);
                Fault::new("Error", "Observation host effect failed")
            })
        });
        match result {
            Ok(value) => Ok(value),
            Err(error) => Err(intercepted.unwrap_or_else(|| js.error(error.kind(), &error.message))),
        }
    }

    fn deep_freeze(&self, value: J::Value) -> JsResult<J> {
        self.call("deepFreeze", &[value])
    }

    pub(super) fn receipt(&self, value: J::Value, event_id: J::Value) -> JsResult<J> {
        let js = self.js;
        let receipt = validated_receipt(js, &value, &event_id)?;
        freeze(js, super::leaf_effect::decode(js, &receipt)?)
    }

    pub(super) fn core_span(&self, input: J::Value) -> JsResult<J> {
        self.publish_span(input, false)
    }

    fn publish_span(&self, input: J::Value, public: bool) -> JsResult<J> {
        let js = self.js;
        // The public span input can carry opaque host values. Keep them in
        // their own realm, including IDs containing unpaired UTF-16 units.
        let trace = js.opt_get_static(&js.get_static(&input, "parent")?, "traceId")?;
        let trace = if js.nullish(&trace) {
            identifier(js, &self.api, 16)?
        } else {
            trace
        };
        let span = identifier(js, &self.api, 8)?;
        let parent = js.opt_get_static(&js.get_static(&input, "parent")?, "spanId")?;
        let parent = if js.nullish(&parent) { js.null() } else { parent };
        let correlation = if public {
            self.call("spanCorrelation", &[trace, span, parent, input])?
        } else {
            let result = js.record_static(&[
                ("traceId", trace),
                ("spanId", span),
                ("parentSpanId", parent),
                ("runId", js.get_static(&input, "runId")?),
            ])?;
            js.spread(&result, js.get_static(&input, "correlation")?)?;
            self.deep_freeze(result)?
        };
        let header = super::observation_context::correlation(js, "traceparent", correlation.clone())?;
        let noop = js.entry("endCoreSpan", |js, _| Ok(js.undefined()))?;
        if public {
            return self.call("spanHandle", &[correlation, header, noop]);
        }
        let end = js.call_static(&noop, "bind", &[js.undefined()])?;
        freeze(
            js,
            js.record(&[("correlation", correlation), ("traceparent", header), ("end", end)])?,
        )
    }

    fn disabled_receipt(&self, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let facts = js.record(&[
            ("eventId", js.get(&event, "eventId")?),
            ("status", js.string("disabled")),
            ("boundary", js.string("none")),
        ])?;
        freeze(
            js,
            self.policy("busReceipt", encode(js, facts)?, |_, _| Ok(Value::Null))?,
        )
    }

    pub(super) fn snapshot(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let result = self
            .read_span(value)?
            .map(|span| {
                let forward = crate::js_glue::callback::slot(js, &self.api, "forwardSpanEnd")?;
                let forward = if js.is_undefined(&forward) {
                    let target = js.function5(move |[input, end, a, b, c]| js.invoke(&end, &input, &[a, b, c]))?;
                    js.set_static(&self.api, "forwardSpanEnd", &target)?;
                    target
                } else {
                    forward
                };
                let end = js.call_static(&forward, "bind", &[js.undefined(), span.input, span.end])?;
                let snapshot = decode(js, span.packet)?;
                js.set_static(&snapshot, "end", &end)?;
                self.deep_freeze(snapshot)
            })
            .transpose();
        match result {
            Ok(value) => Ok(value.unwrap_or_else(|| js.undefined())),
            Err(error) => {
                js.caught(error)?;
                Ok(js.undefined())
            }
        }
    }

    pub(super) fn read_span(&self, input: J::Value) -> JsResult<J, Option<ValidatedSpan<J::Value>>> {
        self.read_span_using(input, |_| Ok(None))
    }

    pub(super) fn read_span_using(
        &self,
        input: J::Value,
        snapshot: impl Fn(&J::Value) -> JsResult<J, Option<Value>>,
    ) -> JsResult<J, Option<ValidatedSpan<J::Value>>> {
        let js = self.js;
        let mut capture = SpanCapture {
            input,
            packet: None,
            correlation: js.undefined(),
            end: js.undefined(),
        };
        match self.facts("spanSnapshot", Value::Null, |kind, key| {
            capture.read(js, (kind, &key), &snapshot)
        }) {
            Ok(Value::Null) => Ok(None),
            Ok(packet) => Ok(Some(ValidatedSpan {
                packet,
                input: capture.input,
                end: capture.end,
            })),
            Err(error) => {
                js.caught(error)?;
                Ok(None)
            }
        }
    }
}

// The receiver and end callback are opaque JS identities. The validated
// correlation and header remain Rust data until they reach their consumer.
pub(super) struct ValidatedSpan<V> {
    pub packet: Value,
    pub input: V,
    pub end: V,
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.freeze_object(value)
}

/// The observer is untrusted. Preserve the five ordered reads even if the
/// first field is malformed. Keep the validated data in Rust for accounting.
pub(super) fn validated_receipt<J: Js>(js: J, value: &J::Value, expected: &J::Value) -> JsResult<J, Value> {
    let mut packet = serde_json::Map::new();
    if js.type_of(value) == Type::Object {
        let mut fields = serde_json::Map::new();
        for (key, kind) in [
            ("eventId", Type::String),
            ("status", Type::String),
            ("durable", Type::Boolean),
            ("boundary", Type::String),
            ("reason", Type::String),
        ] {
            let field = js.get_static(value, key).map_err(|error| {
                let _ = js.caught(error);
                js.error("TypeError", "observation receipt properties could not be read")
            })?;
            if key == "reason" && js.is_undefined(&field) {
                continue;
            }
            let fact = if js.type_of(&field) == kind {
                super::leaf_effect::encode(js, field)?
            } else {
                Value::Null
            };
            fields.insert(key.into(), fact);
        }
        packet.insert("receipt".into(), Value::Object(fields));
    }
    if !js.is_undefined(expected) {
        packet.insert("eventId".into(), super::leaf_effect::encode(js, expected.clone())?);
    }
    crate::observation::dispatch("receipt", &Value::Object(packet), &mut |_, _| Ok(Value::Null))
        .map_err(|fault| js.error(fault.kind(), &fault.message))
}

struct SpanCapture<J: Js> {
    packet: Option<Value>,
    input: J::Value,
    correlation: J::Value,
    end: J::Value,
}

impl<J: Js> SpanCapture<J> {
    fn read(
        &mut self,
        js: J,
        (kind, key): (&str, &Value),
        snapshot: &impl Fn(&J::Value) -> JsResult<J, Option<Value>>,
    ) -> JsResult<J, Value> {
        match kind {
            "hasCorrelation" => {
                if js.type_of(&self.input) != Type::Object {
                    return Ok(Value::Bool(false));
                }
                self.correlation = js.get_static(&self.input, "correlation")?;
                let valid = js.type_of(&self.correlation) == Type::Object;
                if valid {
                    self.packet = snapshot(&self.correlation)?;
                }
                Ok(Value::Bool(valid))
            }
            "field" => {
                let key = key.as_str().unwrap_or_default();
                if let Some(packet) = &self.packet {
                    return Ok(match packet.get(key) {
                        Some(text @ Value::String(_)) => text.clone(),
                        Some(Value::Null) if key == "parentSpanId" => Value::Null,
                        None if key != "parentSpanId" => Value::Null,
                        _ => Value::Bool(false),
                    });
                }
                let value = js.get(&self.correlation, key)?;
                field(js, value, key == "parentSpanId")
            }
            "traceparent" => {
                let header = js.get_static(&self.input, "traceparent")?;
                if js.type_of(&header) == Type::String {
                    scalar(js, header)
                } else {
                    Ok(Value::Null)
                }
            }
            "hasEnd" => {
                self.end = js.get_static(&self.input, "end")?;
                Ok(Value::Bool(js.type_of(&self.end) == Type::Function))
            }
            _ => Err(js.error("Error", "Unknown Core span snapshot effect")),
        }
    }
}

fn field<J: Js>(js: J, value: J::Value, parent: bool) -> JsResult<J, Value> {
    match js.type_of(&value) {
        Type::String => scalar(js, value),
        Type::Null if parent => Ok(Value::Null),
        Type::Undefined if !parent => Ok(Value::Null),
        _ => Ok(Value::Bool(false)),
    }
}

fn scalar<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    if js.is_undefined(&value) || js.nullish(&value) {
        return Ok(Value::Null);
    }
    if let Some(text) = js.text(&value)
        && !text.contains(['\u{fffd}', crate::js_json_utf16::MARKER])
    {
        return Ok(Value::String(text));
    }
    encode(js, value)
}

/// Request entropy only where the correlation policy actually needs an ID.
/// Sampling ahead would change observable crypto calls when a parent is given.
pub(super) fn identifier<J: Js>(js: J, effects: &J::Value, bytes: u8) -> JsResult<J> {
    let draw = js.call_static(effects, "entropySource", &[])?;
    let size = js.number(f64::from(bytes));
    for attempt in 1..=crate::leaf::constants::PLATFORM_RANDOM_ATTEMPTS {
        let row = js.invoke(&draw, &js.undefined(), std::slice::from_ref(&size))?;
        let Some(id) = js
            .text(&row)
            .and_then(|text| crate::leaf::identifier::random_draw(&text, false, attempt))
        else {
            break;
        };
        if !id.is_empty() {
            return Ok(js.string(&id));
        }
    }
    // Let the host construct its realm-specific UnsupportedRuntimeError.
    js.invoke(&draw, &js.undefined(), &[])
}
