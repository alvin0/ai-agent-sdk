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
        let health = observation::snapshot(&json!({
            "queue": from_host(js, queue)?, "delivery": from_host(js, delivery)?,
            "processorFailures": from_host(js, processor_failures)?,
            "stagingFailures": from_host(js, staging_failures)?, "sealed": self.flag("sealed")?,
        }));
        let result = to_host(js, &health)?;
        if health.get("lastFailure").is_some() {
            freeze(js, js.get(&result, "lastFailure")?)?;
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
