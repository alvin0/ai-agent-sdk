use ai_agent_sdk::core::{
    history::{journal::Journal, transactions},
    io::bridge::policy::Fault,
};
use serde_json::{Value, json};
use std::{collections::HashSet, error::Error};

#[test]
fn replays_typescript_journal_transactions() -> Result<(), Box<dyn Error>> {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/history/transactions.json"))?;
    let writes = field(&fixture, "writes").as_array().ok_or("writes")?;
    let outcomes = field(&fixture, "outcomes").as_array().ok_or("outcomes")?;
    let mut replay = Replay::default();
    for (writes, outcome) in writes.iter().zip(outcomes) {
        replay.writes = writes.as_array().ok_or("batch")?.clone();
        replay.next_ids.clone_from(&replay.ids);
        let before = replay.journal.len();
        let result = transactions::dispatch(
            "historyAppend",
            &json!({"count": replay.writes.len(), "maxEntries": 4, "maxBytes": 65_536}),
            &mut |effect, value| replay.effect(effect, &value),
        );
        let result = match result {
            Ok(_) => json!((before + 1..=replay.journal.len()).collect::<Vec<_>>()),
            Err(fault) => json!({"name":fault.name,"message":fault.message}),
        };
        assert_eq!(result, *field(outcome, "result"));
        assert_eq!(json!(replay.surface), *field(outcome, "surface"));
        assert_eq!(json!(replay.journal.generation()), *field(outcome, "generation"));
        assert_eq!(
            json!((1..=replay.journal.len()).collect::<Vec<_>>()),
            *field(outcome, "entries")
        );
    }
    Ok(())
}

#[derive(Default)]
struct Replay {
    journal: Journal,
    writes: Vec<Value>,
    ids: HashSet<String>,
    next_ids: HashSet<String>,
    surface: Vec<u32>,
    failure: Option<Fault>,
}

impl Replay {
    fn effect(&mut self, effect: &str, value: &Value) -> Result<Value, Fault> {
        match effect {
            "length" => Ok(json!(self.journal.len())),
            "baseBytes" => Ok(json!(self.journal.stored_bytes())),
            "cloneOne" => Ok(json!(self.writes.first().map_or(0, bytes))),
            "captureChunk" => self.capture(),
            "validateOne" => self.validate_one(),
            "rethrow" => Err(self
                .failure
                .take()
                .unwrap_or_else(|| Fault::new("Error", "missing failure"))),
            "publishEntries" => {
                self.publish(value.as_f64().unwrap_or_default());
                Ok(Value::Null)
            }
            "captureRetention" | "fork" | "finishChunk" | "freezeOne" | "writeRetained" | "publishRetention"
            | "publishIndex" | "rebuild" => Ok(Value::Null),
            _ => Err(Fault::new("Error", format!("Unexpected effect {effect}"))),
        }
    }

    fn validate_one(&mut self) -> Result<Value, Fault> {
        self.writes.first().map_or(Ok(Value::Null), |write| {
            claim(&mut self.next_ids, write).map(|()| Value::Null)
        })
    }

    fn capture(&mut self) -> Result<Value, Fault> {
        let mut sizes = Vec::new();
        for write in &self.writes {
            if let Err(fault) = claim(&mut self.next_ids, write) {
                self.failure = Some(fault);
                break;
            }
            sizes.push(bytes(write));
        }
        Ok(json!({"sizes":sizes,"failed":self.failure.is_some()}))
    }

    fn publish(&mut self, total: f64) {
        let mut replacements = Vec::new();
        for (write, seq) in self.writes.iter().zip(self.journal.len() + 1..) {
            let targets = field(field(write, "surfaceOp"), "targets").as_array();
            if let Some(targets) = targets {
                self.surface.retain(|seq| !targets.contains(&json!(seq)));
            }
            self.surface.push(seq);
            replacements.push(u8::from(targets.is_some()));
        }
        self.ids.clone_from(&self.next_ids);
        self.journal.commit(&replacements, total);
    }
}

fn claim(ids: &mut HashSet<String>, write: &Value) -> Result<(), Fault> {
    let id = field(field(field(write, "event"), "message"), "id")
        .as_str()
        .unwrap_or_default();
    if ids.insert(id.to_owned()) {
        Ok(())
    } else {
        Err(Fault::new("TypeError", format!("duplicate message id '{id}'")))
    }
}

fn bytes(write: &Value) -> usize {
    field(write, "event").to_string().len()
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}
