//! Captures keep their position among span callbacks. The queue takes the event
//! only when its turn comes, so reentrant observers cannot see a later record.
use super::{Action, Fault, JsonSession, WireFault};
use crate::{composition::Queue, observability::pipeline::Pipeline, run_engine::observation::Event};
use serde_json::{Value, json};
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Records(VecDeque<Box<Event>>);

pub(super) fn retain(records: &mut Option<Records>, actions: Vec<Action>) -> Result<Vec<Action>, WireFault> {
    let Some(records) = records else { return Ok(actions) };
    if !records.0.is_empty() {
        return Err(WireFault::Run(Fault::CompletionOrder));
    }
    Ok(actions
        .into_iter()
        .map(|action| match action {
            Action::Capture { event, checkpoint } => {
                let ticket = json!({"ticket":true,"eventId":event.event_id});
                records.0.push_back(event);
                Action::Retained {
                    event: ticket,
                    checkpoint,
                }
            }
            other => other,
        })
        .collect())
}

impl JsonSession {
    fn take_record(&mut self, id: &str) -> Result<Value, String> {
        let records = self
            .active
            .as_mut()
            .and_then(|active| active.observation.as_mut())
            .and_then(|run| run.records.as_mut())
            .ok_or("No pending capture")?;
        if !records.0.front().is_some_and(|event| event.event_id == id) {
            return Err("Out of order capture".into());
        }
        let event = records.0.pop_front().ok_or("Missing observation")?;
        serde_json::to_value(event).map_err(|error| error.to_string())
    }

    /// A host callback replaced its port method after the session started.
    pub fn read_record(&mut self, id: &str) -> Result<String, String> {
        Ok(crate::js_json_utf16::decode_with(
            self.take_record(id)?.to_string(),
            true,
        ))
    }

    pub fn capture_bus(&mut self, queue: &mut Pipeline, packet: &str) -> Result<String, String> {
        let mut input: Value = crate::js_json_utf16::from_host(packet).map_err(|error| error.to_string())?;
        let id = input.get("id").and_then(Value::as_str).ok_or("Missing event id")?;
        let event = self.take_record(id)?;
        let ids = input.get_mut("ids").map_or(Value::Null, Value::take);
        let outcome = queue.capture(&event, ids).map_err(|error| error.to_string())?;
        Ok(crate::js_json_utf16::decode_with(outcome.to_string(), true))
    }

    pub fn capture_local(&mut self, queue: &mut Queue, id: &str) -> Result<String, String> {
        let event = self.take_record(id)?;
        queue.capture_record(&event).map_err(|error| error.to_string())
    }
}
