//! Terminal run report: Rust reconciles the delivery evidence while the canonical JS record
//! references are kept; any fault is reported as invalid delivery data.

use super::super::{Js, JsResult};
use super::hook;

/// `finalizeRuntimeRunReport(record, previous, terminal, policy)`.
pub(super) fn final_report<J: Js>(
    js: J,
    hooks: &J::Value,
    [record, previous, terminal, policy]: [J::Value; 4],
) -> JsResult<J> {
    let report = (|| {
        let prior = hook(js, hooks, "deliverySummary", &[previous])?;
        let mut fields = Vec::new();
        for key in ["runId", "status", "durable", "boundary", "reason", "delivery"] {
            fields.push((key, js.get(&terminal, key)?));
        }
        let run_id = js.get(&record, "runId")?;
        let policy = js.record(&[
            ("mode", js.get(&policy, "mode")?),
            ("requiredBoundary", js.get(&policy, "requiredBoundary")?),
        ])?;
        let delivery = fields.pop().map(|(_, value)| value).unwrap_or_else(|| js.undefined());
        let delivery = if js.nullish(&delivery) {
            js.undefined()
        } else {
            js.record(&[("pendingRequired", js.get(&delivery, "pendingRequired")?)])?
        };
        fields.push(("delivery", delivery));
        let input = js.record(&[
            ("runId", run_id),
            ("prior", prior),
            ("policy", policy),
            ("terminal", js.record(&fields)?),
        ])?;
        let result = hook(js, hooks, "compositionPolicy", &[js.string("terminalDelivery"), input])?;
        hook(js, hooks, "withTerminalDelivery", &[record.clone(), result])
    })();
    match report {
        Ok(report) => Ok(report),
        Err(error) => {
            js.caught(error)?;
            Err(js.throw(js.construct(&js.get(hooks, "DeliveryDataError")?, &[])?))
        }
    }
}
