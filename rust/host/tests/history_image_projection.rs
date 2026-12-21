use ai_agent_sdk::core::{agent_policy, io::bridge::policy::Fault};
use serde_json::{Value, json};
use std::{error::Error, io};

#[test]
fn projects_the_typescript_retained_event_and_receipts() -> Result<(), Box<dyn Error>> {
    let recording: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/history/retention.json"))?;
    let original = recording.pointer("/writes/0/0/event").ok_or("original event")?;
    let expected = recording.pointer("/snapshot/entries/0/event").ok_or("retained event")?;
    let receipts = recording.get("receipts").and_then(Value::as_array).ok_or("receipts")?;
    let mut host = ImageHost {
        values: vec![original.clone()],
        receipts,
    };
    let result = agent_policy::dispatch("historyRetainEventImages", &json!(2), &mut |kind, payload| {
        host.effect(kind, &payload)
            .map_err(|error| Fault::new("Error", error.to_string()))
    })
    .map_err(|error| io::Error::other(error.message))?;
    assert_eq!(host.value(result.get("slot").ok_or("output slot")?), expected);
    assert_eq!(
        result.pointer("/metrics/imagesPruned").and_then(Value::as_f64),
        Some(2.0)
    );
    assert_eq!(
        result.pointer("/metrics/bytesSaved").and_then(Value::as_f64),
        recording
            .pointer("/metrics/persistedBytesSaved")
            .and_then(Value::as_f64),
    );
    Ok(())
}

struct ImageHost<'a> {
    values: Vec<Value>,
    receipts: &'a [Value],
}

impl ImageHost<'_> {
    fn value(&self, slot: &Value) -> &Value {
        slot.as_u64()
            .and_then(|slot| usize::try_from(slot).ok())
            .and_then(|slot| self.values.get(slot))
            .unwrap_or(&Value::Null)
    }

    fn slot(&mut self, value: Value) -> Value {
        if value.is_null() {
            return Value::Null;
        }
        let slot = self.values.len();
        self.values.push(value);
        json!(slot)
    }

    fn effect(&mut self, kind: &str, payload: &Value) -> Result<Value, Box<dyn Error>> {
        let slot = |index| payload.get(index).unwrap_or(&Value::Null);
        Ok(match kind {
            "inspect" => inspect(self.value(payload)),
            "eventKind" => self.value(payload).get("kind").cloned().unwrap_or_default(),
            "isArray" => json!(self.value(payload).is_array()),
            "values" | "arraySlots" => self.array_slots(kind, payload)?,
            "field" => {
                let key = slot(1).as_str().unwrap_or_default();
                self.slot(self.value(slot(0)).get(key).cloned().unwrap_or_default())
            }
            "replaceImage" => self.replace(payload)?,
            "updateObject" | "updateArray" => {
                let mut owner = self.value(slot(0)).clone();
                let changes = slot(1).as_array().ok_or("changes")?;
                for change in changes {
                    apply(&mut owner, change, self)?;
                }
                self.slot(owner)
            }
            _ => return Err(format!("unexpected image effect {kind}").into()),
        })
    }

    fn array_slots(&mut self, kind: &str, slot: &Value) -> Result<Value, Box<dyn Error>> {
        let values = self.value(slot).as_array().ok_or("array")?.clone();
        let slots = values
            .into_iter()
            .enumerate()
            .map(|(index, value)| {
                let slot = self.slot(value);
                if kind == "values" { slot } else { json!([index, slot]) }
            })
            .collect::<Vec<_>>();
        Ok(json!(slots))
    }

    fn replace(&mut self, slot: &Value) -> Result<Value, Box<dyn Error>> {
        let bytes = self.value(slot).to_string().len();
        let (receipt, rest) = self.receipts.split_first().ok_or("extra replacement")?;
        assert_eq!(receipt.get("serializedBytes"), Some(&json!(bytes)));
        self.receipts = rest;
        let text = agent_policy::dispatch("imagePlaceholder", &Value::Null, &mut |_, _| Ok(json!("[redacted]")))
            .map_err(|error| io::Error::other(error.message))?;
        let block = json!({ "type": "text", "text": text });
        let delta = bytes.checked_sub(block.to_string().len()).ok_or("negative delta")?;
        Ok(json!([self.slot(block), delta]))
    }
}

fn inspect(value: &Value) -> Value {
    if value.is_array() {
        json!("array")
    } else if value.is_object() {
        value.get("type").cloned().unwrap_or(json!("container"))
    } else {
        json!("scalar")
    }
}

fn apply(owner: &mut Value, change: &Value, host: &ImageHost<'_>) -> Result<(), Box<dyn Error>> {
    let replacement = host.value(change.get(1).ok_or("replacement slot")?).clone();
    let location = change.get(0).ok_or("replacement location")?;
    if let Some(key) = location.as_str() {
        owner.as_object_mut().ok_or("object")?.insert(key.into(), replacement);
    } else {
        let index = usize::try_from(location.as_u64().ok_or("array index")?)?;
        *owner.get_mut(index).ok_or("array position")? = replacement;
    }
    Ok(())
}
