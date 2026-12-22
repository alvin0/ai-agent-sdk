use super::{Port, to_host};
use crate::composition::observation;
use crate::js_glue::composition::from_host;
use crate::js_glue::{Js, JsResult, session::freeze};
use serde_json::json;

impl<J: Js> Port<J> {
    pub(super) fn privacy(&self) -> JsResult<J> {
        let js = self.js;
        js.record(&[
            ("content", js.get(&self.get("store")?, "content")?),
            ("redactors", self.get("redactors")?),
            ("includeErrorStacks", self.get("includeErrorStacks")?),
        ])
    }

    pub(super) fn integration_snapshot(&self) -> JsResult<J> {
        freeze(
            self.js,
            self.assign(&[self.js.object()?, self.get("integrationEvidence")?])?,
        )
    }

    pub(super) fn diagnostics(&self) -> JsResult<J> {
        let js = self.js;
        let resource = js.record(&[("resource", self.get("resource")?)])?;
        let ring = self.call("ring", "snapshot", &[])?;
        let health = js.record(&[("observationHealth", self.call("owner", "health", &[])?)])?;
        freeze(js, self.assign(&[resource, ring, health])?)
    }

    pub(super) fn health(&self) -> JsResult<J> {
        let js = self.js;
        let queue = self.call("store", "stats", &[])?;
        let delivery = self.call("scheduler", "health", &[])?;
        let processor_failures = self.get("processorFailures")?;
        let staging_failures = self.get("stagingFailureCount")?;
        let health = observation::health(&json!({
            "queue": from_host(js, queue.clone())?, "delivery": from_host(js, delivery.clone())?,
            "processorFailures": from_host(js, processor_failures.clone())?,
            "stagingFailures": from_host(js, staging_failures.clone())?, "sealed": self.flag("sealed")?,
        }));
        let result = js.record(&[
            (
                "state",
                js.string(
                    health
                        .get("state")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default(),
                ),
            ),
            ("queuedEvents", js.get(&queue, "queuedItems")?),
            ("queuedBytes", js.get(&queue, "queuedBytes")?),
            ("accepted", js.get(&queue, "accepted")?),
            ("exported", js.get(&delivery, "exported")?),
            ("droppedVerbose", js.get(&queue, "evictedVerbose")?),
            ("droppedNormal", js.get(&queue, "evictedNormal")?),
            ("criticalRejected", js.get(&queue, "criticalRejected")?),
            ("processorFailures", processor_failures),
            (
                "exporterFailures",
                self.sum(&js.get(&delivery, "exporterFailures")?, &staging_failures),
            ),
            ("flushTimeouts", js.get(&delivery, "flushTimeouts")?),
        ])?;
        let last_export = js.get(&delivery, "lastExportAt")?;
        if !js.is_undefined(&last_export) {
            js.define(&result, "lastExportAt", &last_export)?;
        }
        if let Some(failure) = health.get("lastFailure").filter(|failure| !failure.is_null()) {
            js.define(&result, "lastFailure", &freeze(js, to_host(js, failure)?)?)?;
        }
        js.define(&result, "integrationEvidence", &self.integration_snapshot()?)?;
        freeze(js, result)
    }

    pub(super) fn logger(&self, correlation: Option<J::Value>, context: J::Value) -> JsResult<J> {
        if self.flag("admissionClosed")? {
            return self.hook_value("CLOSED_RUNTIME_LOGGER");
        }
        let js = self.js;
        let target = self.privacy()?;
        for (key, value) in [
            ("resource", self.get("resource")?),
            ("platform", self.get("platform")?),
            ("minimumLevel", self.get("minimumLevel")?),
            (
                "isClosed",
                self.callback(|port, _| Ok(port.js.boolean(port.flag("admissionClosed")?)))?,
            ),
            (
                "capture",
                self.callback(|port, args| port.call("owner", "capture", args))?,
            ),
            (
                "integration",
                self.callback(|port, args| {
                    if let Some(outcome) = args.first().and_then(|value| port.js.text(value)) {
                        port.increment(&port.get("integrationEvidence")?, &outcome)?;
                    }
                    Ok(port.js.undefined())
                })?,
            ),
        ] {
            js.set(&target, key, &value)?;
        }
        if let Some(correlation) = correlation {
            self.hook("createCorrelatedRuntimeLogger", &[target, correlation, context])
        } else {
            self.hook("createRuntimeLogger", &[target, context])
        }
    }
}
