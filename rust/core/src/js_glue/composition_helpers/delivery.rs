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

/// `validateDeliveryAck(value, batch)`: accepted ids are captured, bounded and frozen.
pub(super) fn delivery_ack<J: Js>(js: J, hooks: &J::Value, value: J::Value, batch: J::Value) -> JsResult<J> {
    let ack = (|| {
        let source = hook(js, hooks, "objectValue", &[value])?;
        let accepted = js.object()?;
        let state = js.record(&[
            ("hooks", hooks.clone()),
            ("source", source),
            ("batch", batch.clone()),
            ("accepted", accepted.clone()),
        ])?;
        let effect = super::super::callback::bind_callback(js, &state, move |[state, kind, payload]| {
            ack_fact(js, &state, js.text(&kind).as_deref(), payload)
        })?;
        hook(
            js,
            hooks,
            "compositionPolicy",
            &[js.string("deliveryAck"), js.null(), effect],
        )?;
        let result = js.record(&[
            ("batchId", js.get(&batch, "id")?),
            ("acceptedEventIds", js.get(&accepted, "acceptedEventIds")?),
            ("acceptedRunIds", js.get(&accepted, "acceptedRunIds")?),
        ])?;
        super::freeze(js, result)
    })();
    match ack {
        Ok(ack) => Ok(ack),
        Err(error) => {
            js.caught(error)?;
            let error = js.construct(
                &js.get(hooks, "DeliveryAckError")?,
                &[js.string("Observation acknowledgment is invalid")],
            )?;
            js.set_static(&error, "code", &js.string("OBSERVATION_ACK_INVALID"))?;
            js.set_static(&error, "name", &js.string("DeliveryAckError"))?;
            Err(js.throw(error))
        }
    }
}

fn ack_fact<J: Js>(js: J, state: &J::Value, kind: Option<&str>, payload: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let source = js.get(state, "source")?;
    let batch = js.get(state, "batch")?;
    match kind {
        Some("matchesId") => {
            let id = hook(js, &hooks, "ownData", &[source, js.string("batchId")])?;
            Ok(js.boolean(js.equal(&id, &js.get(&batch, "id")?)))
        }
        Some("allowed") => {
            let (list, field) = if js.equal(&payload, &js.string("acceptedEventIds")) {
                ("events", "eventId")
            } else {
                ("runRecords", "runId")
            };
            let scalar = js.get(&hooks, "scalar")?;
            let state = js.record(&[("scalar", scalar), ("field", js.string(field))])?;
            let pick = super::super::callback::bind_callback(js, &state, move |[state, item, _]| {
                let field = js.text(&js.get(&state, "field")?).unwrap_or_default();
                js.invoke(&js.get(&state, "scalar")?, &js.undefined(), &[js.get(&item, &field)?])
            })?;
            js.call(&js.get(&batch, list)?, "map", &[pick])
        }
        _ => {
            let key = js.get(&payload, "0")?;
            let limit = js.get(&payload, "1")?;
            let max_length = js.get(&payload, "2")?;
            let name = js.text(&key).unwrap_or_default();
            let raw = hook(js, &hooks, "ownData", &[source, key])?;
            let items = hook(js, &hooks, "arrayData", &[raw, limit])?;
            let bounded = super::super::callback::bind_callback(js, &max_length, move |[max_length, id, _]| {
                let fits = js.type_of(&id) == super::super::Type::String
                    && js
                        .numeric(&js.get(&id, "length")?)
                        .zip(js.numeric(&max_length))
                        .is_some_and(|(length, max)| length <= max);
                Ok(if fits { id } else { js.null() })
            })?;
            let captured = js.call(&items, "map", &[bounded])?;
            js.set(
                &js.get(state, "accepted")?,
                &name,
                &super::freeze(js, captured.clone())?,
            )?;
            Ok(captured)
        }
    }
}
