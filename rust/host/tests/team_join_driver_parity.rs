use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, HostError, Value},
        team::join,
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, rc::Rc};

struct Replay {
    scenario: String,
    synthesis: bool,
    wakes: u32,
    trace: Vec<&'static str>,
}

impl Replay {
    fn call(&mut self, effect: &'static str, payload: Value) -> Result<Value, HostError> {
        match effect {
            "outstanding" => return Ok(json!(0)),
            "synthesis" => return Ok(json!(self.synthesis)),
            "exhausted" => return Ok(json!(self.wakes == 3)),
            "reports" | "preparing" | "inputs" | "workers" => return Ok(json!(false)),
            "joinCollaboration" => self.trace.push("collaboration"),
            "joinMembers" => {
                self.trace.push("members");
                if self.scenario == "member rejects" {
                    return Err(HostError::Callback(json!({ "handle": 42 })));
                }
            }
            "joinClosing" => self.trace.push("closing"),
            "awaitLead" => self.trace.extend(["idle", "check lead"]),
            "flushReports" => self.trace.push("flushed"),
            "observeSynthesis" | "synthesisExhausted" => {}
            "wakeLead" => {
                assert_eq!(payload, "All workers settled — synthesize now.");
                self.trace.extend(["inject", "wake"]);
                self.wakes += 1;
                self.synthesis = self.scenario == "exhaust synthesis";
            }
            _ => return Err(HostError::Other(format!("Unexpected join effect {effect}"))),
        }
        Ok(Value::Null)
    }
}

#[tokio::test]
async fn replays_managed_join_with_tokio_host() -> Result<(), Box<dyn Error>> {
    let fixtures: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/join.json"))?;
    for fixture in fixtures {
        let scenario = fixture
            .get("scenario")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let synthesis = matches!(scenario.as_str(), "synthesize once" | "exhaust synthesis");
        let replay = Rc::new(RefCell::new(Replay {
            scenario,
            synthesis,
            wakes: 0,
            trace: Vec::new(),
        }));
        let mut host = TokioHost::new()?;
        for effect in [
            "outstanding",
            "synthesis",
            "exhausted",
            "reports",
            "preparing",
            "inputs",
            "workers",
            "joinCollaboration",
            "joinMembers",
            "joinClosing",
            "awaitLead",
            "flushReports",
            "observeSynthesis",
            "synthesisExhausted",
            "wakeLead",
        ] {
            let replay = Rc::clone(&replay);
            host = host.with_callback(effect, async move |input, _| replay.borrow_mut().call(effect, input));
        }
        let rejected = match join::run(&host, &AbortSignal::default()).await {
            Ok(_) => false,
            Err(error) => {
                assert_eq!(error, json!({ "handle": 42 }));
                true
            }
        };
        let replay = replay.borrow();
        assert_eq!(
            fixture,
            json!({ "scenario": replay.scenario, "trace": replay.trace, "rejected": rejected })
        );
    }
    Ok(())
}
