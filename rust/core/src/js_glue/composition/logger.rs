use super::{from_host, policy};
use crate::js_glue::{Js, JsResult, callback::callback_with, session::property};
use serde_json::{Value, json};

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let target = js.get(args, "0")?;
    let context = js.get(args, "1")?;
    let hooks = js.get(args, "2")?;
    let correlation = capture_correlation(js, args, &hooks)?;
    let context = invoke(js, &hooks, "objectValue", &[context])?;
    let keys = js.call(&js.global_value("Reflect")?, "ownKeys", std::slice::from_ref(&context))?;
    if js
        .elements(&keys)?
        .iter()
        .any(|key| !matches!(js.text(key).as_deref(), Some("scope" | "fields")))
    {
        return Err(js.error("TypeError", "Invalid runtime logger context"));
    }
    let read = |key| {
        invoke(
            js,
            &hooks,
            "ownData",
            &[context.clone(), js.string(key), js.boolean(false)],
        )
    };
    let scope = read("scope")?;
    let fields = read("fields")?;
    let scope = if js.is_undefined(&scope) {
        scope
    } else {
        invoke(js, &hooks, "boundedText", &[scope, js.number(64.0)])?
    };
    let logger = Logger {
        js,
        data: js.record(&[("target", target), ("hooks", hooks)])?,
    };
    let fields = logger.safe_fields(if js.nullish(&fields) { js.object()? } else { fields })?;
    let origin = logger.platform("monotonicNow", &[])?;
    let correlation = match correlation {
        Some(correlation) => correlation,
        None => logger.hook(
            "deepFreeze",
            &[js.record(&[
                ("traceId", logger.random(16.0)?),
                ("spanId", logger.random(8.0)?),
                ("parentSpanId", js.null()),
                ("runId", logger.random(16.0)?),
            ])?],
        )?,
    };
    let shared = js.record(&[
        ("target", logger.get("target")?),
        ("hooks", logger.get("hooks")?),
        ("origin", origin),
        ("correlation", correlation),
        ("scope", scope),
        ("sequence", js.number(1.0)),
    ])?;
    build(js, shared, fields)
}

fn capture_correlation<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J, Option<J::Value>> {
    Ok(if js.equal(&js.get(args, "length")?, &js.number(4.0)) {
        let copy = js.object()?;
        js.spread(&copy, js.get(args, "3")?)?;
        Some(invoke(js, hooks, "deepFreeze", &[copy])?)
    } else {
        None
    })
}

fn build<J: Js>(js: J, data: J::Value, fields: J::Value) -> JsResult<J> {
    let receiver = js.object()?;
    let state = js.record(&[("shared", data), ("bound", fields), ("receiver", receiver.clone())])?;
    let logger = Logger {
        js,
        data: js.get(&state, "shared")?,
    };
    for level in crate::composition::logger::LEVELS {
        let method = callback_with(js, &state, move |js, state, args| {
            let logger = Logger {
                js,
                data: js.get(&state, "shared")?,
            };
            logger.write(level, &state, args)?;
            Ok(js.undefined())
        })?;
        property(js, &receiver, level, ("value", method))?;
    }
    let child = callback_with(js, &state, |js, state, args| {
        let data = js.get(&state, "shared")?;
        let logger = Logger { js, data: data.clone() };
        if logger.closed()? {
            return js.get(&state, "receiver");
        }
        let fields = logger.merge(&state, arg(js, args, 0))?;
        build(js, data, fields)
    })?;
    property(js, &receiver, "child", ("value", child))?;
    logger.hook(
        "bindRuntimeLoggerPlatform",
        &[receiver.clone(), logger.target("platform")?],
    )?;
    Ok(receiver)
}

struct Logger<J: Js> {
    js: J,
    data: J::Value,
}

impl<J: Js> Logger<J> {
    fn get(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.data, name)
    }

    fn target(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.get("target")?, name)
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        invoke(self.js, &self.get("hooks")?, name, args)
    }

    fn platform(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.target("platform")?, name, args)
    }

    fn random(&self, len: f64) -> JsResult<J> {
        self.platform("randomHex", &[self.js.number(len)])
    }

    fn closed(&self) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.call(&self.get("target")?, "isClosed", &[])?))
    }

    fn safe_fields(&self, fields: J::Value) -> JsResult<J> {
        let js = self.js;
        let cloned = self.hook("cloneJsonObject", &[fields])?;
        let result = self.hook(
            "sanitizeObservationData",
            &[js.record(&[("fields", cloned)])?, self.get("target")?],
        )?;
        js.get(&result, "fields")
    }

    fn merge(&self, state: &J::Value, extra: J::Value) -> JsResult<J> {
        let js = self.js;
        let merged = js.object()?;
        js.spread(&merged, js.get(state, "bound")?)?;
        js.spread(&merged, self.hook("cloneJsonObject", &[extra])?)?;
        self.safe_fields(merged)
    }

    fn write(&self, level: &str, state: &J::Value, args: &[J::Value]) -> JsResult<J, ()> {
        let js = self.js;
        if self.closed()? {
            return Ok(());
        }
        let message = arg(js, args, 0);
        if !js.string_units(&message).is_some_and(|length| length <= 2048.0) {
            return Err(js.error("TypeError", "Invalid runtime log message"));
        }
        let fields = arg(js, args, 1);
        let fields = self.merge(state, if js.is_undefined(&fields) { js.object()? } else { fields })?;
        let target = self.get("target")?;
        let integration = match self.hook("validateIntegrationEvidence", std::slice::from_ref(&fields)) {
            Ok(value) => js.truthy(&value),
            Err(error) => {
                js.call(&target, "integration", &[js.string("rejected")])?;
                return Err(error);
            }
        };
        let priority = policy(
            js,
            "runtimeLogDecision",
            &json!([level, from_host(js, self.target("minimumLevel")?)?]),
            |_, _| Ok(Value::Null),
        )?;
        let Some(priority) = priority.as_str() else {
            if integration {
                js.call(&target, "integration", &[js.string("filtered")])?;
            }
            return Ok(());
        };
        let event = self.event((level, priority), message, fields)?;
        let result = js.call(&target, "capture", &[event])?;
        if integration {
            let status = if js.equal(&js.get(&result, "status")?, &js.string("accepted")) {
                "accepted"
            } else {
                "rejected"
            };
            js.call(&target, "integration", &[js.string(status)])?;
        }
        Ok(())
    }

    fn event(&self, (level, priority): (&str, &str), message: J::Value, fields: J::Value) -> JsResult<J> {
        let js = self.js;
        let id = self.random(16.0)?;
        let sequence = self.get("sequence")?;
        let number = js
            .numeric(&sequence)
            .filter(|number| *number <= 9_007_199_254_740_991.0)
            .ok_or_else(|| js.error("RangeError", "Runtime logger sequence exhausted"))?;
        js.set(&self.data, "sequence", &js.number(number + 1.0))?;
        let wall = self.platform("wallNow", &[])?;
        let date = js.new_instance("Date", &[wall])?;
        let occurred = js.call(&date, "toISOString", &[])?;
        let now = self.platform("monotonicNow", &[])?;
        let elapsed = js.numeric(&now).unwrap_or(f64::NAN) - js.numeric(&self.get("origin")?).unwrap_or(f64::NAN);
        let elapsed = if elapsed < 0.0 { 0.0 } else { elapsed };
        let resource = self.target("resource")?;
        let correlation = self.get("correlation")?;
        let data = js.record(&[
            ("level", js.string(level)),
            ("message", self.hook("redactInlineSecrets", &[message])?),
        ])?;
        let scope = self.get("scope")?;
        if !js.is_undefined(&scope) {
            js.define(&data, "scope", &scope)?;
        }
        js.define(&data, "fields", &fields)?;
        self.hook(
            "deepFreeze",
            &[js.record(&[
                ("schemaVersion", js.number(1.0)),
                ("eventId", id),
                ("sequence", sequence),
                ("name", js.string("sdk.log")),
                ("phase", js.string("point")),
                ("occurredAt", occurred),
                ("monotonicMs", js.number(elapsed)),
                ("priority", js.string(priority)),
                ("resource", resource),
                ("correlation", correlation),
                ("data", data),
            ])?],
        )
    }
}

fn arg<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}

fn invoke<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}
