//! A local SDK record never requires a delivery slot. If *any* legal event fits the
//! batch, both new and duplicate IDs receive an accepted receipt. The bounded staging
//! area contains only fields proven unchanged by the privacy pass.
use super::{InvalidDeliveryBudget, Queue};
use crate::observation::{constants::MAX_EVENT_BYTES, local};
use serde_json::Value;

const PAGE: usize = 16;

impl Queue {
    /// Stage one page of privacy-stable facts if every row is eligible.
    pub(super) fn defer(&mut self, events: &[Value]) -> Result<Option<Vec<Value>>, InvalidDeliveryBudget> {
        let Some(ring) = &self.local else { return Ok(None) };
        let largest = u32::try_from(MAX_EVENT_BYTES).map_err(|_| InvalidDeliveryBudget)?;
        if self.closed
            || self.retain
            || events.len() > PAGE
            || !ring.staging
            || !self
                .budget
                .batch_fits(f64::from(largest), f64::from(ring.config.envelope))
        {
            return Ok(None);
        }
        if !events.iter().all(|event| local::defer(event, &ring.config.resource)) {
            return Ok(None);
        }
        if ring.pending.len() + events.len() > PAGE {
            self.commit_records()?;
        }
        let mut receipts = Vec::with_capacity(events.len());
        for event in events {
            let id = event
                .get(0)
                .or_else(|| event.get("eventId"))
                .ok_or(InvalidDeliveryBudget)?;
            receipts.push(super::receipt(id, "accepted", true)?);
            self.ring()?.pending.push(event.clone());
        }
        Ok(Some(receipts))
    }

    /// Apply staged admission, ordering and eviction before the next observation.
    pub(in crate::composition::queue) fn commit_records(&mut self) -> Result<(), InvalidDeliveryBudget> {
        let Some(ring) = &mut self.local else { return Ok(()) };
        let mut page = std::mem::take(&mut ring.pending);
        for facts in page.drain(..) {
            let event = local::project(facts).ok_or(InvalidDeliveryBudget)?;
            let length = local::bytes(&event);
            self.local_receipt(event, length)?;
        }
        self.ring()?.pending = page;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{InvalidDeliveryBudget, Queue};
    use serde_json::{Value, json};

    fn resource() -> Value {
        json!({"sdkName":"ai-agent-sdk","sdkVersion":"1.0","runtime":"node","runtimeId":"rt"})
    }

    fn event(sequence: u32) -> Value {
        let correlation = json!({"traceId":"b123456789abcdef0123456789abcdef","spanId":"0123456789abcdef",
            "parentSpanId":null,"runId":"run-b","modelCallId":"call-b"});
        json!([format!("{sequence:032x}"), sequence, "sdk.model.call","start","2026-05-01T11:00:00.000Z",
            1.5, resource(), correlation, {"position":sequence}])
    }

    fn queue(batch: u32, retain: bool) -> Result<Queue, InvalidDeliveryBudget> {
        let settings = json!({"maxEvents":16,"maxBytes":1_048_576,"maxBatchEvents":16,"maxBatchBytes":batch});
        let mut queue = Queue::new(&settings, retain)?;
        queue.apply(
            "initializeLocal",
            &json!({"maxEvents":16,"maxBytes":1_048_576,
            "content":"none","resource":resource(),"envelope":100}),
        )?;
        Ok(queue)
    }

    #[test]
    fn eager_and_lazy_diagnostics_match_across_duplicates_eviction_and_close() -> Result<(), InvalidDeliveryBudget> {
        let mut lazy = queue(100_000, false)?;
        let mut eager = queue(10_000, false)?;
        for n in 1..=40 {
            let input = json!([event(n), event(n)]).to_string();
            assert_eq!(lazy.capture_local(&input)?, eager.capture_local(&input)?);
            if n == 1 {
                assert_eq!(lazy.ring()?.pending.len(), 2);
                assert!(eager.ring()?.pending.is_empty());
            }
        }
        let mut secret = event(41);
        *secret.get_mut(8).ok_or(InvalidDeliveryBudget)? = json!({"authorization":"should-not-persist"});
        for queue in [&mut lazy, &mut eager] {
            queue.capture_local(&json!([secret]).to_string())?;
            assert!(queue.ring()?.pending.is_empty());
            queue.capture_local(&json!([event(42)]).to_string())?;
            queue.apply("seal", &Value::Null)?;
        }
        let snapshot = lazy.apply("localSnapshot", &Value::Null)?;
        assert_eq!(snapshot, eager.apply("localSnapshot", &Value::Null)?);
        assert_eq!(snapshot.get("evictedEvents").and_then(Value::as_f64), Some(26.0));
        assert!(!snapshot.to_string().contains("should-not-persist"));
        assert_eq!(lazy.apply("stats", &Value::Null)?, eager.apply("stats", &Value::Null)?);
        Ok(())
    }

    #[test]
    fn a_reader_or_a_delivery_target_observes_all_prior_facts() -> Result<(), InvalidDeliveryBudget> {
        for retain in [false, true] {
            let mut queue = queue(100_000, retain)?;
            let record = crate::observation::local::project(event(1)).ok_or(InvalidDeliveryBudget)?;
            queue.capture_record(&record)?;
            assert_eq!(queue.ring()?.pending.is_empty(), retain);
            let snapshot = queue.apply("localSnapshot", &Value::Null)?;
            assert_eq!(snapshot.pointer("/events/0"), Some(&record));
            assert!(queue.ring()?.pending.is_empty());
        }
        Ok(())
    }
}
