use super::{Attempts, freeze, timestamp};
use crate::{
    accounting::policy::{TerminalDelivery, terminal_delivery},
    js_glue::{Js, JsResult, promise::Scope},
};

use crate::leaf::error_codes::OBSERVABILITY_AUDIT_UNAVAILABLE as AUDIT_UNAVAILABLE;
const CAPTURE_REJECTED: &str = "OBSERVABILITY_CAPTURE_REJECTED";

impl<J: Js> Attempts<J> {
    pub(super) async fn checkpoint(
        &self,
        scope: &Scope<J>,
        request: (J::Value, J::Value),
        span: &J::Value,
    ) -> JsResult<J, ()> {
        let js = self.js;
        let tracker = self.host("tracker")?;
        self.adjust(&tracker, "pending", 1.0)?;
        let (event, signal) = request;
        let result = self.receipt(scope, &event, signal).await;
        let outcome = result.and_then(|receipt| self.accept_checkpoint(&tracker, &receipt, span));
        if let Err(error) = outcome {
            let failure = js.caught(error)?;
            if self.number_at(&tracker, "pending")? > 0.0 {
                self.adjust(&tracker, "pending", -1.0)?;
            }
            let known = js.is_instance(&failure, &js.get_static(&self.hooks, "AgentSdkError")?)?
                && js.equal(&js.get_static(&failure, "code")?, &js.string(AUDIT_UNAVAILABLE));
            if known {
                return Err(js.throw(failure));
            }
            self.adjust(&tracker, "rejected", 1.0)?;
            js.set_static(
                &tracker,
                "lastFailure",
                &self.hook("safeErrorRecord", std::slice::from_ref(&failure))?,
            )?;
            self.reject_span(span)?;
            return Err(self.audit_error(Some(failure))?);
        }
        Ok(())
    }

    async fn receipt(&self, scope: &Scope<J>, event: &J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let port = self.host("port")?;
        let raw = if js.truthy(&js.get_static(&port, "checkpoint")?) {
            let input = event.clone();
            let callback =
                js.function(move |_| js.call_static(&port, "checkpoint", &[input.clone(), signal.clone()]))?;
            scope
                .wait_result(self.hook("observationAsyncEffect", &[js.string("checkpoint"), callback]))
                .await?
        } else {
            freeze(
                js,
                js.record_static(&[
                    ("eventId", js.get_static(event, "eventId")?),
                    ("status", js.string("rejected")),
                    ("durable", js.boolean(false)),
                    ("boundary", js.string("none")),
                    ("reason", js.string("exporter-unavailable")),
                ])?,
            )?
        };
        self.hook("validateCaptureReceipt", &[raw, js.get_static(event, "eventId")?])
    }

    fn accept_checkpoint(&self, tracker: &J::Value, receipt: &J::Value, span: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        self.adjust(tracker, "pending", -1.0)?;
        self.hook("applyReceipt", &[tracker.clone(), receipt.clone(), js.boolean(true)])?;
        let status = js.get_static(receipt, "status")?;
        let accepted = js.equal(&status, &js.string("accepted"));
        let durable = accepted && js.truthy(&js.get_static(receipt, "durable")?);
        if terminal_delivery(accepted, durable, true) == TerminalDelivery::Accepted {
            return Ok(());
        }
        if accepted {
            self.adjust(tracker, "rejected", 1.0)?;
        }
        let message = js.call_static(
            &js.string("provider-attempt audit checkpoint was "),
            "concat",
            &[status],
        )?;
        let error = freeze(
            js,
            js.record_static(&[
                ("type", js.string("ObservationCheckpointError")),
                ("message", message),
                ("code", js.string(CAPTURE_REJECTED)),
            ])?,
        )?;
        js.set_static(tracker, "lastFailure", &error)?;
        self.reject_span(span)?;
        Err(self.audit_error(None)?)
    }

    fn adjust(&self, tracker: &J::Value, key: &str, delta: f64) -> JsResult<J, ()> {
        let value = self.number_at(tracker, key)? + delta;
        self.js.set(tracker, key, &self.js.number(value))
    }

    fn reject_span(&self, span: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        js.call_static(
            span,
            "end",
            &[js.string("rejected"), timestamp(js)?, self.scope("monotonicMs")?],
        )?;
        Ok(())
    }

    fn audit_error(&self, cause: Option<J::Value>) -> JsResult<J, J::Error> {
        let js = self.js;
        let mut args = vec![
            js.string("audit observation is unavailable before provider dispatch"),
            js.string(AUDIT_UNAVAILABLE),
        ];
        if let Some(cause) = cause {
            args.push(js.record_static(&[("cause", cause)])?);
        }
        Ok(js.throw(js.construct(&js.get_static(&self.hooks, "AgentSdkError")?, &args)?))
    }
}
