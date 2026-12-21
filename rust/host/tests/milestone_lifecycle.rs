use ai_agent_sdk::{
    TokioHost,
    core::{io::HostError, memory::milestones},
};
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, future::ready, rc::Rc};

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_milestone_lifecycle() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/memory/milestones.json"))?;
    let steps = field(&fixture, "commands").as_array().ok_or("commands")?;
    let expected = field(&fixture, "rows").as_array().ok_or("rows")?;
    let replay = Rc::new(RefCell::new(Replay {
        input: field(&fixture, "inputs").as_array().ok_or("inputs")?.clone(),
        pending: field(&fixture, "milestones").as_array().ok_or("milestones")?.clone(),
        ..Replay::default()
    }));
    let host = replay_host(&replay)?;
    for (step, expected) in steps.iter().zip(expected) {
        let count = replay.borrow_mut().prepare(step);
        milestones::project(&host, count)
            .await
            .map_err(|fault| fault.to_string())?;
        let mut replay = replay.borrow_mut();
        let effects = std::mem::take(&mut replay.effects);
        assert_eq!(
            json!({
                "text":replay.output,"effects":effects,"compacted":replay.compacted,"skipped":replay.skipped,
            }),
            *expected
        );
    }
    Ok(())
}

fn replay_host(replay: &Rc<RefCell<Replay>>) -> Result<TokioHost, Box<dyn Error>> {
    let mut host = TokioHost::new()?;
    for name in [
        "selection",
        "balance",
        "description",
        "stage",
        "hasArchive",
        "archive",
        "disposed",
        "assertSignal",
        "skipped",
        "publish",
        "completedCount",
        "matches",
        "replace",
        "invalidate",
    ] {
        let replay = replay.clone();
        host = host.with_callback(name, move |data, _| ready(replay.borrow_mut().effect(name, &data)));
    }
    Ok(host)
}

#[derive(Default)]
struct Replay {
    input: Vec<Value>,
    pending: Vec<Value>,
    first_round: bool,
    output: Vec<Value>,
    milestone: Value,
    stage: Value,
    completed: Value,
    through: Value,
    effects: Vec<Value>,
    compacted: u64,
    skipped: u64,
}

impl Replay {
    fn prepare(&mut self, step: &Value) -> usize {
        self.output.clone_from(&self.input);
        if *step == "redact"
            && let Some(item) = self.output.get_mut(1)
        {
            *item = json!("Redacted evidence");
        }
        let count = if self.first_round { 0 } else { self.pending.len() };
        self.first_round = true;
        count
    }

    fn effect(&mut self, name: &str, data: &Value) -> Result<Value, HostError> {
        Ok(match name {
            "selection" => self.selection(data),
            "balance" | "hasArchive" => json!(true),
            "disposed" => json!(false),
            "assertSignal" => Value::Null,
            "description" => self.milestone.clone(),
            "stage" => {
                self.stage = data.clone();
                json!(900)
            }
            "archive" => {
                self.effects.push(field(&self.milestone, "id").clone());
                Value::Null
            }
            "skipped" => {
                self.skipped += 1;
                Value::Null
            }
            "publish" => {
                self.completed = self.stage.clone();
                self.through = field(&self.milestone, "throughSeq").clone();
                self.compacted += 1;
                Value::Null
            }
            "completedCount" => json!(u8::from(!self.completed.is_null())),
            "matches" => json!(self.output.get(1) == self.input.get(1)),
            "replace" => {
                if let Some(row) = self.output.get_mut(1) {
                    *row = self.completed.clone();
                }
                Value::Null
            }
            "invalidate" => {
                self.completed = Value::Null;
                Value::Null
            }
            _ => {
                return Err(HostError::Callback(
                    json!({"message":format!("Unexpected callback {name}")}),
                ));
            }
        })
    }

    fn selection(&mut self, data: &Value) -> Value {
        self.milestone = data
            .as_u64()
            .and_then(|slot| usize::try_from(slot).ok())
            .and_then(|slot| self.pending.get(slot))
            .cloned()
            .unwrap_or_default();
        json!({
            "through":field(&self.milestone,"throughSeq"),"last":3,"completedThrough":self.through,
            "surface":[[1,"constraint",false],[2,"evidence",false],[3,"latest",false]],
            "visible":["constraint","evidence","latest"],"covered":[],
        })
    }
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}
