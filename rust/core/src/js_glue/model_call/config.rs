use super::freeze;
use crate::js_glue::{Js, JsResult, Type};

pub(in crate::js_glue) fn capture<J: Js>(js: J, input: J::Value, hooks: J::Value) -> JsResult<J> {
    let config = Config { js, hooks };
    let context_key = js.get(&input, "context")?;
    let context_key = if js.nullish(&context_key) {
        js.object()?
    } else {
        context_key
    };
    let supplied = config.context_value(&input, "correlation")?;
    let run_id = config.correlation_id(&supplied, "runId")?;
    let call_id = config.correlation_id(&supplied, "modelCallId")?;
    let scope_id = if js.equal(&js.opt_get(&supplied, "runId")?, &run_id) {
        run_id.clone()
    } else {
        js.undefined()
    };
    let scope = config.hook(
        "scopeFor",
        &[context_key, scope_id, config.context_value(&input, "scope")?],
    )?;
    let started_at = config.timestamp()?;
    let started_monotonic = config.hook("nowMonotonic", &[])?;
    let port = config.port(&input)?;
    let tracker = js.record(&[
        ("accepted", js.number(0.0)),
        ("rejected", js.number(0.0)),
        ("pending", js.number(0.0)),
        ("reached", js.string("none")),
    ])?;
    let mode = config.mode(&port, &tracker)?;
    let arguments = SpanArguments {
        supplied,
        run_id,
        call_id,
        started_at,
        scope,
    };
    let span = config.span(&port, &tracker, &arguments)?;
    let make = config.make_event(input.clone(), arguments.scope.clone(), span.clone())?;
    let capture = config.capture_event(port.clone(), tracker.clone())?;
    let host = js.record(&[
        ("input", input.clone()),
        ("scope", arguments.scope.clone()),
        ("span", span.clone()),
        ("port", port.clone()),
        ("tracker", tracker),
        ("mode", mode),
        ("runId", arguments.run_id),
        ("modelCallId", arguments.call_id),
        ("capture", capture),
    ])?;
    config.publish(host, make, (arguments.started_at, started_monotonic))
}

struct Config<J: Js> {
    js: J,
    hooks: J::Value,
}

struct SpanArguments<J: Js> {
    supplied: J::Value,
    run_id: J::Value,
    call_id: J::Value,
    started_at: J::Value,
    scope: J::Value,
}

impl<J: Js> Config<J> {
    fn publish(&self, host: J::Value, make: J::Value, started: (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let constructor = js.get(&self.hooks, "ModelCallAttempts")?;
        let accounting = js.construct(&constructor, std::slice::from_ref(&host))?;
        let effective = self.invocation(&host, &accounting)?;
        let options = js.get(&js.get(&host, "input")?, "options")?;
        let data = js.record(&[
            ("provider", js.get(&options, "provider")?),
            ("model", js.get(&options, "model")?),
            ("operation", js.string("stream")),
        ])?;
        let start = js.invoke(&make, &js.undefined(), &[js.string("start"), data])?;
        js.call(&host, "capture", &[start])?;
        // Attempt callbacks root accounting, which keeps the original host.
        // Keep callbacks on a separate record so the host cannot own those roots.
        let result = js.object()?;
        js.call(&js.global_value("Object")?, "assign", &[result.clone(), host])?;
        for (key, value) in [
            ("makeEvent", make),
            ("accounting", accounting),
            ("effectiveContext", effective),
            ("startedAt", started.0),
            ("startedMonotonic", started.1),
        ] {
            js.set(&result, key, &value)?;
        }
        Ok(result)
    }

    fn hook(&self, operation: &str, args: &[J::Value]) -> JsResult<J> {
        super::continue_call(self.js, &self.hooks, operation, args)
    }

    fn is(&self, value: &J::Value, name: &str) -> bool {
        self.js.equal(value, &self.js.string(name))
    }

    fn context_value(&self, input: &J::Value, property: &str) -> JsResult<J> {
        self.js.opt_get(&self.js.get(input, "context")?, property)
    }

    fn timestamp(&self) -> JsResult<J> {
        let js = self.js;
        js.call(&js.new_instance("Date", &[])?, "toISOString", &[])
    }

    fn correlation_id(&self, supplied: &J::Value, key: &str) -> JsResult<J> {
        let js = self.js;
        if js.type_of(&js.opt_get(supplied, key)?) == Type::String
            && js.truthy(&js.get(&js.get(supplied, key)?, "length")?)
        {
            js.get(supplied, key)
        } else {
            self.hook("createOperationId", &[])
        }
    }

    fn port(&self, input: &J::Value) -> JsResult<J> {
        let port = self.context_value(input, "observation")?;
        if !self.js.nullish(&port) {
            return Ok(port);
        }
        let default = self.js.get(input, "defaultObservation")?;
        if self.js.nullish(&default) {
            self.js.get(&self.hooks, "NOOP_OBSERVATION_PORT")
        } else {
            Ok(default)
        }
    }

    fn mode(&self, port: &J::Value, tracker: &J::Value) -> JsResult<J> {
        let js = self.js;
        let configured = js.get(port, "mode").and_then(|mode| {
            if ["operational", "reliable", "audit"]
                .into_iter()
                .any(|value| self.is(&mode, value))
            {
                Ok(mode)
            } else {
                Err(js.error("TypeError", "observation delivery mode is invalid"))
            }
        });
        match configured {
            Ok(mode) => Ok(mode),
            Err(error) => {
                self.save_error(tracker, error)?;
                Ok(js.string("operational"))
            }
        }
    }

    fn span(&self, port: &J::Value, tracker: &J::Value, args: &SpanArguments<J>) -> JsResult<J> {
        let js = self.js;
        let parent = self.hook("validParent", std::slice::from_ref(&args.supplied))?;
        let input = js.record(&[("name", js.string("sdk.model.call")), ("runId", args.run_id.clone())])?;
        if !js.is_undefined(&parent) {
            js.define(&input, "parent", &parent)?;
        }
        let correlation = js.record(&[("modelCallId", args.call_id.clone())])?;
        for key in ["conversationId", "turnId", "sessionId"] {
            if !js.is_undefined(&js.opt_get(&args.supplied, key)?) {
                js.define(&correlation, key, &js.get(&args.supplied, key)?)?;
            }
        }
        js.define(&input, "correlation", &correlation)?;
        js.define(&input, "startedAt", &args.started_at)?;
        js.define(&input, "monotonicMs", &js.call(&args.scope, "monotonicMs", &[])?)?;
        self.hook("openContainedSpan", &[port.clone(), input, tracker.clone()])
    }

    fn make_event(&self, input: J::Value, scope: J::Value, span: J::Value) -> JsResult<J> {
        let js = self.js;
        let config = Self {
            js,
            hooks: self.hooks.clone(),
        };
        let create = js.function5(move |[input, scope, span, phase, data]| {
            let event = js.record(&[
                ("schemaVersion", js.number(1.0)),
                ("eventId", config.hook("createOperationId", &[])?),
                ("sequence", js.call(&scope, "nextSequence", &[])?),
                ("name", js.string("sdk.model.call")),
                ("phase", phase),
                ("occurredAt", config.timestamp()?),
                ("monotonicMs", js.call(&scope, "monotonicMs", &[])?),
                ("priority", js.string("critical")),
                ("resource", js.get(&input, "resource")?),
                ("correlation", js.get(&span, "correlation")?),
                ("data", data),
            ])?;
            config.hook("deepFreeze", &[event])
        })?;
        js.bind_private(&create, &[js.undefined(), input, scope, span])
    }

    fn capture_event(&self, port: J::Value, tracker: J::Value) -> JsResult<J> {
        let js = self.js;
        let config = Self {
            js,
            hooks: self.hooks.clone(),
        };
        js.function(move |[event, _, _]| {
            let result = config.deliver(&port, &tracker, &event);
            if let Err(error) = result {
                let old = js.numeric(&js.get(&tracker, "rejected")?).unwrap_or(f64::NAN);
                let count = u8::from(config.is(&js.get(&event, "priority")?, "critical"));
                js.set(&tracker, "rejected", &js.number(old + f64::from(count)))?;
                config.save_error(&tracker, error)?;
            }
            Ok(js.undefined())
        })
    }

    fn deliver(&self, port: &J::Value, tracker: &J::Value, event: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let raw = self.hook("captureObservation", &[port.clone(), event.clone()])?;
        let receipt = super::super::observation_port::validated_receipt(js, &raw, &js.get_static(event, "eventId")?)?;
        if self.is(&js.get_static(event, "priority")?, "critical") {
            let accepted = receipt.get("status").and_then(serde_json::Value::as_str) == Some("accepted");
            let boundary = receipt
                .get("boundary")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("none");
            super::support::account(js, tracker, accepted, &js.string(boundary))?;
        }
        Ok(())
    }

    fn save_error(&self, tracker: &J::Value, error: J::Error) -> JsResult<J, ()> {
        let js = self.js;
        js.set(
            tracker,
            "lastFailure",
            &self.hook("safeErrorRecord", &[js.caught(error)?])?,
        )
    }

    fn invocation(&self, host: &J::Value, accounting: &J::Value) -> JsResult<J> {
        let js = self.js;
        let input = js.get(host, "input")?;
        let span = js.get(host, "span")?;
        let scope = js.get(host, "scope")?;
        let port = js.get(host, "port")?;
        let context = js.record(&[
            ("observation", port),
            ("resource", js.get(&input, "resource")?),
            ("correlation", js.get(&span, "correlation")?),
        ])?;
        let owner = self.context_value(&input, "terminalCheckpointOwner")?;
        let owner = if js.nullish(&owner) {
            js.string("model-call")
        } else {
            owner
        };
        js.define(&context, "terminalCheckpointOwner", &owner)?;
        js.define(&context, "scope", &scope)?;
        for key in ["logger", "agentId", "providerOptions"] {
            if !js.is_undefined(&self.context_value(&input, key)?) {
                js.define(&context, key, &self.context_value(&input, key)?)?;
            }
        }
        self.attempt_callbacks(&context, accounting)?;
        freeze(js, context)
    }

    fn attempt_callbacks(&self, context: &J::Value, accounting: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        // Bind the accounting receiver in JS so request ownership remains visible to the collector.
        let declare = js.function(move |[attempts, _, _]| {
            js.set(&attempts, "declared", &js.boolean(true))?;
            Ok(js.undefined())
        })?;
        let start = js.get(accounting, "startProviderAttempt")?;
        let retry = js.get(accounting, "recordProviderRetry")?;
        let declare = js.bind_private(&declare, &[js.undefined(), accounting.clone()])?;
        js.set(context, "declareProviderAttemptAccounting", &declare)?;
        for (name, callback) in [("startProviderAttempt", start), ("recordProviderRetry", retry)] {
            let bound = js.call(&callback, "bind", std::slice::from_ref(accounting))?;
            js.set(context, name, &bound)?;
        }
        Ok(())
    }
}
