use ai_agent_sdk::core::{
    io::bridge::{PolicyResult, policy_fault},
    skill::provider_snapshot,
};
use serde_json::{Value, json};
use std::error::Error;

#[test]
fn replays_typescript_provider_snapshot_admission() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/skill/provider-snapshot.json"
    ))?;
    let rows = fixture.get("rows").and_then(Value::as_array).ok_or("rows")?;
    let expected = fixture.get("outcomes").and_then(Value::as_array).ok_or("outcomes")?;
    for (row, expected) in rows.iter().zip(expected) {
        let mut host = Replay {
            root: field(row, "input").clone(),
            ..Replay::default()
        };
        host.current = host.root.clone();
        let reference = field(row, "kind") == "reference";
        let operation = if reference {
            "providerSkillReference"
        } else {
            "providerCatalogSnapshot"
        };
        let hints = field(row, "hints");
        let config = json!({
            "provider": "fixture", "maxBytes": hints.get("maxBytes"), "maxSkills": hints.get("maxSkills"),
            "strict": hints.get("strictCandidates"),
        });
        let result = provider_snapshot::dispatch(operation, &config, &mut |kind, payload| host.call(kind, &payload));
        assert_eq!(json!(host.diagnostics), *field(expected, "diagnostics"));
        if expected.get("error").is_some() {
            let error = result.err().ok_or("unexpected acceptance")?;
            assert_eq!(field(&error, "name"), "TypeError");
        } else {
            let value = result.map_err(|fault| fault.to_string())?;
            let value = if reference {
                host.attach(value)
            } else {
                json!({ "revision": value, "candidates": host.candidates, "references": host.references })
            };
            assert_eq!(value, *field(expected, "value"));
        }
    }
    Ok(())
}

#[derive(Default)]
struct Replay {
    root: Value,
    current: Value,
    nested: Value,
    locator: Value,
    staged: (Value, Value),
    candidates: Vec<Value>,
    references: Vec<Value>,
    diagnostics: Vec<Value>,
}

impl Replay {
    fn call(&mut self, kind: &str, payload: &Value) -> PolicyResult {
        Ok(match kind {
            "object" => Value::Null,
            "keys" => keys(&self.current),
            "field" => self.read(payload)?,
            "catalogLength" => json!(field(&self.root, "candidates").as_array().map(Vec::len)),
            "initialBytes" => json!(
                json!({"revision":payload,"candidates":[],"references":[]})
                    .to_string()
                    .len()
            ),
            "candidate" => {
                self.current = field(&self.root, "candidates")
                    .get(
                        payload
                            .as_u64()
                            .and_then(|index| usize::try_from(index).ok())
                            .unwrap_or_default(),
                    )
                    .cloned()
                    .unwrap_or_default();
                Value::Null
            }
            "diagnostic" => {
                self.diagnostics.push(payload.clone());
                Value::Null
            }
            "duplicate" => return Err(policy_fault("TypeError", "duplicate fixture identity")),
            "locator" => {
                self.locator = field(&self.current, "locator").clone();
                Value::Null
            }
            "invocation" | "resourceBase" => {
                self.nested = field(&self.current, kind).clone();
                keys(&self.nested)
            }
            "nested" => field(&self.nested, payload.as_str().unwrap_or_default()).clone(),
            "stage" => {
                self.staged = (
                    self.attach(payload.get(0).cloned().unwrap_or_default()),
                    self.attach(payload.get(1).cloned().unwrap_or_default()),
                );
                json!(self.staged.0.to_string().len() + self.staged.1.to_string().len())
            }
            "commit" => {
                let (item, reference) = std::mem::take(&mut self.staged);
                self.candidates.push(item);
                self.references.push(reference);
                Value::Null
            }
            _ => return Err(policy_fault("Error", format!("Unexpected fixture effect {kind}"))),
        })
    }

    fn read(&self, payload: &Value) -> PolicyResult {
        let key = payload.get(0).and_then(Value::as_str).unwrap_or_default();
        match self.current.get(key) {
            Some(value) => Ok(value.clone()),
            None if payload.get(1) == Some(&Value::Bool(true)) => Ok(Value::Null),
            _ => Err(policy_fault("TypeError", "Missing fixture field")),
        }
    }

    fn attach(&self, mut value: Value) -> Value {
        if !self.locator.is_null()
            && let Some(fields) = value.as_object_mut()
        {
            fields.insert("locator".into(), self.locator.clone());
        }
        value
    }
}

fn keys(value: &Value) -> Value {
    value
        .as_object()
        .map_or(Value::Null, |fields| json!(fields.keys().collect::<Vec<_>>()))
}

fn field<'a>(value: &'a Value, field: &str) -> &'a Value {
    value.get(field).unwrap_or(&Value::Null)
}
