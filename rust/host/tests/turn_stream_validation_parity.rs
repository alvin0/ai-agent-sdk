use ai_agent_sdk::core::{
    agent_loop::validation,
    io::{Value, bridge::policy::Fault},
};
use serde_json::json;
use std::error::Error;

#[derive(Default)]
struct Values(Vec<Value>);

impl Values {
    fn describe(&mut self, value: Option<Value>) -> Value {
        let Some(value) = value else {
            return json!(["undefined"]);
        };
        let kind = match value {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        };
        let id = self.0.len();
        let scalar = if value.is_object() || value.is_array() {
            Value::Null
        } else {
            value.clone()
        };
        self.0.push(value);
        json!([kind, scalar, id])
    }

    fn read(&self, handle: &Value) -> Option<&Value> {
        self.0.get(usize::try_from(handle.as_u64()?).ok()?)
    }

    fn call(&mut self, kind: &str, payload: &Value, input: &Value) -> Result<Value, Fault> {
        match kind {
            "root" => Ok(self.describe(Some(input.clone()))),
            "field" => {
                let value = payload
                    .get(0)
                    .and_then(|id| self.read(id))
                    .and_then(|object| object.get(payload.get(1)?.as_str()?))
                    .cloned();
                Ok(self.describe(value))
            }
            "emptyField" => Ok(json!(
                payload
                    .get(0)
                    .and_then(|id| self.read(id))
                    .and_then(|object| object.get(payload.get(1)?.as_str()?))
                    .and_then(Value::as_str)
                    .is_some_and(str::is_empty)
            )),
            "indexNegative" => Ok(json!(
                self.read(payload)
                    .and_then(|object| object.get("index"))
                    .and_then(Value::as_f64)
                    .is_some_and(|index| index < 0.0)
            )),
            "hasIndex" => Ok(json!(
                self.read(payload).is_some_and(|object| object.get("index").is_some())
            )),
            "typeString" => Ok(self
                .read(payload)
                .and_then(|object| object.get("type"))
                .cloned()
                .unwrap_or_default()),
            "usageSnapshot" => Ok(self.describe(self.read(payload).cloned())),
            "reverse" => {
                let array = self
                    .read(payload)
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                Ok(Value::Array(
                    array
                        .into_iter()
                        .rev()
                        .map(|value| self.describe(Some(value)))
                        .collect(),
                ))
            }
            _ => Err(Fault::new("Error", format!("Unknown validation effect {kind}"))),
        }
    }
}

#[test]
fn replays_stream_chunk_and_content_validation() -> Result<(), Box<dyn Error>> {
    let fixtures: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/turn-stream/validation.json"
    ))?;
    for record in fixtures {
        let mut values = Values::default();
        let input = record.get("input").unwrap_or(&Value::Null);
        let limit = record.get("limit").unwrap_or(&Value::Null);
        let actual = validation::dispatch(limit, &mut |kind, payload| values.call(kind, &payload, input));
        let message = actual.err().map(|fault| fault.message);
        assert_eq!(
            message.as_deref(),
            record.get("error").and_then(Value::as_str),
            "{input}"
        );
    }
    Ok(())
}
