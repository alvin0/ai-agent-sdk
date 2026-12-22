use super::{
    Js, JsResult, Type,
    composition::{from_host, to_host},
    model_metadata,
    session::freeze,
};
use crate::io::bridge::policy::Fault;
use serde_json::Value;

const COUNTERS: [&str; 4] = ["accepted", "rejected", "pending", "reached"];
const LIMITS: [&str; 4] = [
    "maxModelCalls",
    "maxAttemptsPerCall",
    "maxToolCalls",
    "maxSerializedBytes",
];

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.get_static(args, "0")?;
    let support = Support {
        js,
        hooks: js.get_static(args, "1")?,
    };
    let first = js.get_static(args, "2")?;
    let second = || js.get_static(args, "3");
    let third = || js.get_static(args, "4");
    match js.text(&operation).as_deref() {
        Some("limits") => support.limits(&first),
        Some("usagePolicy") => support.usage(&first),
        Some("mode") => support.mode(&first, &second()?),
        Some("openSpan") => support.open_span(&first, &second()?, &third()?),
        Some("receipt") => support.update(&first, &second()?, false),
        Some("merge") => support.update(&first, &second()?, true),
        Some("summary") => support.summary(&first, second()?, &third()?),
        Some("operationCounts") => support.deep_freeze(support.hook("rustOperationCounts", &[first, second()?])?),
        Some("errorData") => error_data(js, &first),
        Some("spanInput") => span_input(js, &first, second()?, &third()?),
        Some("limitError") => support.limit_error(first),
        Some("resource") => support.resource(&first),
        Some("serializedBytes") => serialized_bytes(js, first),
        Some("event") => support.event(&first, second()?, &third()?),
        _ => Err(js.error("TypeError", "Unknown ledger support operation")),
    }
}

struct Support<J: Js> {
    js: J,
    hooks: J::Value,
}

impl<J: Js> Support<J> {
    fn hook(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get_static(&self.hooks, name)?, &js.undefined(), args)
    }

    fn deep_freeze(&self, value: J::Value) -> JsResult<J> {
        self.hook("deepFreeze", &[value])
    }

    fn limits(&self, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let result = policy(js, "ledgerLimits", Value::Null, |key| {
            let value = js.opt_get(input, key)?;
            if js.is_undefined(&value) || js.equal(&value, &js.string("auto")) || finite(js, &value)? {
                from_host(js, value)
            } else {
                Ok(Value::Bool(false))
            }
        })?;
        let output = js.object()?;
        for key in LIMITS {
            let value = result.get(key).filter(|value| !value.is_null());
            let value = value.map_or_else(|| Ok(js.number(f64::INFINITY)), |value| to_host(js, value))?;
            js.define(&output, key, &value)?;
        }
        freeze(js, output)
    }

    fn usage(&self, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let result = policy(js, "ledgerUsagePolicy", Value::Null, |field| {
            usage_fact(js, input, field)
        })?;
        let output = to_host(js, &result)?;
        set_optional(js, &output, input, "estimator")?;
        freeze(js, output)
    }

    fn mode(&self, port: &J::Value, tracker: &J::Value) -> JsResult<J> {
        let js = self.js;
        let read = || {
            let mode = js.get_static(port, "mode")?;
            let mode = if js.type_of(&mode) == Type::String {
                from_host(js, mode)?
            } else {
                Value::Null
            };
            to_host(js, &policy(js, "ledgerDeliveryMode", mode, |_| Ok(Value::Null))?)
        };
        match read() {
            Ok(mode) => Ok(mode),
            Err(error) => {
                self.failure(tracker, error)?;
                Ok(js.string("operational"))
            }
        }
    }

    fn open_span(&self, port: &J::Value, input: &J::Value, tracker: &J::Value) -> JsResult<J> {
        let js = self.js;
        let open = || {
            let span = js.call_static(port, "openSpan", std::slice::from_ref(input))?;
            let span = self.hook("snapshotObservationSpan", &[span])?;
            if !js.is_undefined(&span)
                && js.equal(
                    &js.get_static(&js.get_static(&span, "correlation")?, "runId")?,
                    &js.get_static(input, "runId")?,
                )
            {
                Ok(span)
            } else {
                Err(js.error("TypeError", "observation backend returned an invalid run span"))
            }
        };
        match open() {
            Ok(span) => Ok(span),
            Err(error) => {
                self.failure(tracker, error)?;
                self.hook("createCoreSpan", std::slice::from_ref(input))
            }
        }
    }

    fn failure(&self, tracker: &J::Value, error: J::Error) -> JsResult<J, ()> {
        let record = self.hook("safeErrorRecord", &[self.js.caught(error)?])?;
        self.js.set(tracker, "lastFailure", &record)
    }

    fn update(&self, tracker: &J::Value, input: &J::Value, merge: bool) -> JsResult<J> {
        let js = self.js;
        let (operation, prior, next) = if merge {
            (
                "ledgerDeliveryMerge",
                copy(js, tracker, &COUNTERS)?,
                copy(
                    js,
                    input,
                    &[
                        "acceptedCritical",
                        "rejectedCritical",
                        "pendingCritical",
                        "reachedBoundary",
                    ],
                )?,
            )
        } else {
            let status = js.get_static(input, "status")?;
            let prior = copy(js, tracker, &COUNTERS)?;
            let boundary = if js.equal(&status, &js.string("accepted")) {
                js.get_static(input, "boundary")?
            } else {
                js.undefined()
            };
            (
                "ledgerReceipt",
                prior,
                js.record(&[("status", status), ("boundary", boundary)])?,
            )
        };
        let payload = js.record(&[("tracker", prior), ("next", next)])?;
        let result = policy(js, operation, from_host(js, payload)?, |_| Ok(Value::Null))?;
        js.call_static(
            &js.global_value("Object")?,
            "assign",
            &[tracker.clone(), to_host(js, &result)?],
        )?;
        if merge && !js.is_undefined(&js.opt_get_static(input, "lastFailure")?) {
            js.set(tracker, "lastFailure", &js.get_static(input, "lastFailure")?)?;
        }
        Ok(js.undefined())
    }

    fn summary(&self, port: &J::Value, mode: J::Value, tracker: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.equal(port, &js.get_static(&self.hooks, "NOOP_OBSERVATION_PORT")?) {
            return self.hook("disabledDeliverySummary", &[]);
        }
        let payload = js.record(&[("mode", mode), ("tracker", copy(js, tracker, &COUNTERS)?)])?;
        let result = policy(js, "ledgerDeliverySummary", from_host(js, payload)?, |_| {
            Ok(Value::Null)
        })?;
        let result = to_host(js, &result)?;
        set_optional(js, &result, tracker, "lastFailure")?;
        self.deep_freeze(result)
    }

    fn limit_error(&self, message: J::Value) -> JsResult<J> {
        let js = self.js;
        let constructor = js.get_static(&self.hooks, "AgentSdkError")?;
        Err(js.throw(js.construct(&constructor, &[message, js.string("LEDGER_LIMIT_EXCEEDED")])?))
    }

    fn resource(&self, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let resource = if js.is_undefined(&js.get_static(options, "resource")?) {
            js.record(&[
                ("sdkName", js.string("ai-agent-sdk")),
                ("sdkVersion", js.get_static(&self.hooks, "SDK_VERSION")?),
                ("runtime", js.string("unknown")),
            ])?
        } else {
            let resource = js.object()?;
            js.spread(&resource, js.get_static(options, "resource")?)?;
            resource
        };
        self.deep_freeze(resource)
    }

    fn event(&self, scope: &J::Value, resource: J::Value, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let [name, phase, correlation, data] =
            ["name", "phase", "correlation", "data"].map(|field| js.get_static(input, field));
        let (name, phase, correlation, data) = (name?, phase?, correlation?, data?);
        let id = self.hook("createOperationId", &[])?;
        let sequence = js.call_static(scope, "nextSequence", &[])?;
        let at = js.call_static(&js.new_instance("Date", &[])?, "toISOString", &[])?;
        let ms = js.call_static(scope, "monotonicMs", &[])?;
        self.deep_freeze(js.record(&[
            ("schemaVersion", js.number(1.0)),
            ("eventId", id),
            ("sequence", sequence),
            ("name", name),
            ("phase", phase),
            ("occurredAt", at),
            ("monotonicMs", ms),
            ("priority", js.string("critical")),
            ("resource", resource),
            ("correlation", correlation),
            ("data", data),
        ])?)
    }
}

fn usage_fact<J: Js>(js: J, input: &J::Value, field: &str) -> JsResult<J, Value> {
    match field {
        "estimatorId" => {
            let estimator = js.opt_get_static(input, "estimator")?;
            let id = js.opt_get_static(&estimator, "id")?;
            if js.type_of(&id) != Type::String {
                return Ok(Value::Null);
            }
            from_host(js, js.get_static(&js.get_static(input, "estimator")?, "id")?)
        }
        "estimatorPresent" => {
            let estimator = js.get_static(input, "estimator")?;
            Ok(Value::Bool(
                js.type_of(&js.get_static(&estimator, "estimate")?) == Type::Function,
            ))
        }
        _ => {
            let value = js.opt_get(input, field)?;
            if js.nullish(&value) || js.type_of(&value) == Type::String || finite(js, &value)? {
                from_host(js, value)
            } else {
                Ok(Value::Bool(false))
            }
        }
    }
}

pub(super) fn policy<J: Js>(
    js: J,
    name: &str,
    input: Value,
    mut effect: impl FnMut(&str) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    let mut exception = None;
    let result = crate::agent_policy::dispatch(name, &input, &mut |step, _| {
        effect(step).map_err(|error| {
            exception = Some(error);
            Fault {
                handle: Some(0),
                ..Fault::new("Error", "Ledger support effect failed")
            }
        })
    });
    result.map_err(|fault| exception.unwrap_or_else(|| js.error(fault.name, &fault.message)))
}

fn set_optional<J: Js>(js: J, target: &J::Value, input: &J::Value, field: &'static str) -> JsResult<J, ()> {
    if !js.is_undefined(&js.opt_get_static(input, field)?) {
        js.define(target, field, &js.get_static(input, field)?)?;
    }
    Ok(())
}

fn copy<J: Js>(js: J, source: &J::Value, fields: &[&'static str]) -> JsResult<J> {
    let target = js.object()?;
    for &field in fields {
        js.define(&target, field, &js.get_static(source, field)?)?;
    }
    Ok(target)
}

fn finite<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    Ok(js.truthy(&js.call_static(&js.global_value("Number")?, "isFinite", std::slice::from_ref(value))?))
}

fn error_data<J: Js>(js: J, error: &J::Value) -> JsResult<J> {
    let result = copy(js, error, &["type", "message"])?;
    for key in ["code", "retryable", "status"] {
        set_optional(js, &result, error, key)?;
    }
    if !js.is_undefined(&js.get_static(error, "causeTypes")?) {
        let causes = model_metadata::array_copy(js, js.get_static(error, "causeTypes")?)?;
        js.define(&result, "causeTypes", &causes)?;
    }
    Ok(result)
}

fn span_input<J: Js>(js: J, options: &J::Value, id: J::Value, clock: &J::Value) -> JsResult<J> {
    let value = js.record(&[("name", js.string("sdk.agent.run")), ("runId", id)])?;
    set_optional(js, &value, options, "parent")?;
    let correlation = js.object()?;
    set_optional(js, &correlation, options, "conversationId")?;
    set_optional(js, &correlation, options, "sessionId")?;
    js.define(&value, "correlation", &correlation)?;
    for key in ["startedAt", "monotonicMs"] {
        js.define(&value, key, &js.get_static(clock, key)?)?;
    }
    Ok(value)
}

fn serialized_bytes<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let encoded = js.call_static(&js.global_value("JSON")?, "stringify", &[value])?;
    if js.is_undefined(&encoded) {
        return Ok(js.number(0.0));
    }
    let buffer = js.call_static(&js.new_instance("TextEncoder", &[])?, "encode", &[encoded])?;
    js.get_static(&buffer, "byteLength")
}
