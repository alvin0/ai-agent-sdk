use ai_agent_sdk::{
    TokioHost,
    core::{io::Value, team::worker},
};
use serde_json::json;
use std::{cell::RefCell, error::Error, rc::Rc};

#[tokio::test]
async fn replays_worker_input_publication() -> Result<(), Box<dyn Error>> {
    let expected: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/input-glue.json"))?;
    let replay = Rc::new(RefCell::new(Replay {
        trace: vec![json!("admit")],
        ..Replay::default()
    }));
    let mut host = TokioHost::new()?;
    for name in [
        "original",
        "idle",
        "dispatch",
        "publish",
        "release",
        "dependents",
        "activity",
    ] {
        let replay = Rc::clone(&replay);
        host = host.with_callback(name, async move |input, _| Ok(replay.borrow_mut().effect(name, &input)));
    }
    let plan = json!({"id":1,"previous":null,"held":false,"interrupt":false});
    worker::run(&host, &plan.to_string())
        .await
        .map_err(|error| error.to_string())?;
    let replay = replay.borrow();
    assert_eq!(
        expected,
        json!({
            "trace": replay.trace, "admitted": ["worker"], "outstanding": [],
            "status": replay.publication.get("status"), "result": replay.publication.get("result"),
        })
    );
    Ok(())
}

#[derive(Default)]
struct Replay {
    trace: Vec<Value>,
    publication: Value,
}

impl Replay {
    fn effect(&mut self, name: &str, input: &Value) -> Value {
        match name {
            "idle" | "dependents" => self.trace.push(json!(name)),
            "dispatch" => {
                self.trace.extend([
                    json!({"from":"lead","target":"worker","message":"continue"}),
                    json!("dispatch"),
                ]);
                return json!({"worker":"worker","agentId":"agent","conversationId":"thread",
                    "text":"answer","structured":{"saved":1}});
            }
            "publish" => {
                self.trace
                    .push(json!({"target":"worker","outcome":input.get("outcome")}));
                self.trace.push(input.get("summary").cloned().unwrap_or_default());
                self.publication = input.clone();
            }
            _ => {}
        }
        Value::Null
    }
}
