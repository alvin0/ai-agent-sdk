use super::{Js, JsResult, Ledger, freeze, from_host};
use crate::js_glue::Type;
use serde_json::Value;

impl<J: Js> Ledger<J> {
    pub(super) fn initialize(&self, options: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        self.set("scope", self.hook("createObservationRunScope", &[])?)?;
        let [started, monotonic] = self.clock()?;
        self.set("startedAt", started.clone())?;
        self.set("startedMonotonic", monotonic.clone())?;
        self.set(
            "tracker",
            js.record(&[
                ("accepted", js.number(0.0)),
                ("rejected", js.number(0.0)),
                ("pending", js.number(0.0)),
                ("reached", js.string("none")),
            ])?,
        )?;
        self.set("estimationClosed", js.new_instance("AbortController", &[])?)?;
        self.set("modelCalls", js.new_instance("Map", &[])?)?;
        self.set("errors", js.array(&[])?)?;
        self.configure(options)?;
        let clocks = js.record(&[("startedAt", started), ("monotonicMs", monotonic)])?;
        let span_input = self.hook("ledgerSpanInput", &[options.clone(), self.get("runId")?, clocks])?;
        self.set("runSpan", self.open_span(span_input)?)?;
        let correlation = self.field("runSpan", "correlation")?;
        self.set("traceId", js.get(&correlation, "traceId")?)?;
        self.set("modelInvocation", self.invocation(options, correlation.clone())?)?;
        let data = js.record(&[
            ("agentId", js.get(options, "agentId")?),
            ("mode", js.get(options, "mode")?),
            ("maxTurns", js.get(options, "maxTurns")?),
        ])?;
        self.emit("sdk.agent.run", "start", [correlation, data])
    }

    fn configure(&self, options: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let option = |key| js.get(options, key);
        self.run("ledgerInit", Value::Null, |step, _| {
            let value = match step {
                "agentId" => return self.string_fact(&option("agentId")?),
                "maxTurns" => option("maxTurns")?,
                _ => {
                    let id = self.fallback(option("runId")?, || self.hook("createOperationId", &[]))?;
                    self.set("runId", id.clone())?;
                    return self.string_fact(&id);
                }
            };
            match js.type_of(&value) {
                Type::String | Type::Number => from_host(js, value),
                _ => Ok(Value::Null),
            }
        })?;
        self.set(
            "port",
            self.fallback(option("observation")?, || self.field("hooks", "NOOP_OBSERVATION_PORT"))?,
        )?;
        self.owned
            .observes
            .set(!js.equal(&self.get("port")?, &self.field("hooks", "NOOP_OBSERVATION_PORT")?));
        self.set("resource", self.hook("ledgerResource", std::slice::from_ref(options))?)?;
        self.set(
            "mode",
            self.hook("observationMode", &[self.get("port")?, self.get("tracker")?])?,
        )?;
        let limits = self.hook("resolveLimits", &[option("limits")?])?;
        self.owned.max_tool_calls.set(
            js.numeric(&js.get_static(&limits, "maxToolCalls")?)
                .unwrap_or(f64::INFINITY),
        );
        self.owned.max_serialized_bytes.set(
            js.numeric(&js.get_static(&limits, "maxSerializedBytes")?)
                .unwrap_or(f64::INFINITY),
        );
        self.set("limits", limits)?;
        self.set(
            "usagePolicy",
            self.hook("resolveUsagePolicy", &[option("usagePolicy")?])?,
        )?;
        self.set(
            "budget",
            self.fallback(option("cumulativeTokenBudget")?, || Ok(js.boolean(false)))?,
        )?;
        self.set(
            "defectMode",
            self.fallback(option("defectMode")?, || Ok(js.string("production")))?,
        )
    }

    fn invocation(&self, options: &J::Value, correlation: J::Value) -> JsResult<J> {
        let js = self.js;
        let logger = js.opt_call(options, "logger", std::slice::from_ref(&correlation))?;
        let invocation = js.record(&[
            ("observation", self.get("port")?),
            ("agentId", js.get(options, "agentId")?),
            ("correlation", correlation),
            ("terminalCheckpointOwner", js.string("agent-run")),
            ("scope", self.get("scope")?),
        ])?;
        if !js.is_undefined(&logger) {
            js.define(&invocation, "logger", &logger)?;
        }
        if !js.is_undefined(&js.get(options, "providerOptions")?) {
            js.define(&invocation, "providerOptions", &js.get(options, "providerOptions")?)?;
        }
        freeze(js, invocation)
    }

    pub(super) fn string_fact(&self, value: &J::Value) -> JsResult<J, Value> {
        if self.js.type_of(value) == Type::String {
            from_host(self.js, value.clone())
        } else {
            Ok(Value::Null)
        }
    }
}
