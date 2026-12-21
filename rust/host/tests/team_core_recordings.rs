use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, HostError, Value, bridge::policy::Fault},
        team::{Board, Notices, Receipts, board_driver, coordination, dispatch},
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, io, rc::Rc};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn board_error(error: Value) -> io::Error {
    io::Error::other(error.to_string())
}

#[derive(Default)]
struct Scenario {
    events: RefCell<Vec<Value>>,
    command: RefCell<Value>,
    notices: RefCell<Notices>,
    snapshot: RefCell<Value>,
}

impl Scenario {
    fn publish(&self, event: &Value) -> Result<(), HostError> {
        let change = field(event, "change");
        self.events.borrow_mut().push(self.describe("commit", change));
        let after = field(event, "after");
        let input = json!({ "before": self.snapshot.replace(after.clone()), "after": after });
        let feedback = Notices::apply(&self.notices, "changed", &input.to_string(), |kind, payload| {
            let payload = serde_json::from_str::<Value>(payload).map_err(|error| error.to_string())?;
            let value = match kind {
                "roster" => json!({ "lead": "lead", "members": (["alice", "bob", "lead"].map(|name| {
                    json!({ "name": name, "status": "idle", "local": true })
                })) }),
                "inject" => {
                    self.events
                        .borrow_mut()
                        .push(json!(["notice", field(&payload, "name"), field(&payload, "text")]));
                    json!(true)
                }
                "wake" => {
                    self.events.borrow_mut().push(json!(["wake", payload]));
                    Value::Null
                }
                _ => return Err(format!("Unexpected notice callback {kind}")),
            };
            Ok(json!({ "value": value }).to_string())
        })
        .map_err(|error| HostError::Other(error.to_string()))?;
        let reply: Result<Value, Value> =
            serde_json::from_str(&feedback).map_err(|error| HostError::Other(error.to_string()))?;
        reply.map(|_| ()).map_err(HostError::Callback)
    }

    fn describe(&self, phase: &str, change: &Value) -> Value {
        let task = field(change, "task");
        json!([
            phase,
            field(&self.command.borrow(), "actor"),
            field(change, "operation"),
            field(task, "id"),
            field(task, "revision")
        ])
    }

    fn host(self: &Rc<Self>) -> TestResult<TokioHost> {
        let approving = self.clone();
        let publishing = self.clone();
        Ok(TokioHost::new()?
            .with_callback("board.begin", async |_, _| Ok(Value::Null))
            .with_callback("board.approve", async move |change, _| {
                approving
                    .events
                    .borrow_mut()
                    .push(approving.describe("before", &change));
                if field(&approving.command.borrow(), "reject") == true {
                    return Err(HostError::Callback(
                        json!({ "name": "Error", "message": "gate denied", "same": true }),
                    ));
                }
                Ok(Value::Null)
            })
            .with_callback("board.changed", async move |event, _| {
                publishing.publish(&event)?;
                Ok(Value::Null)
            }))
    }
}

#[tokio::test]
async fn replays_typescript_board_schedules_with_tokio_host() -> TestResult {
    let fixtures: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/collaboration.json"))?;
    for record in array(&fixtures) {
        let scenario = Rc::new(Scenario::default());
        let host = scenario.host()?;
        let board = RefCell::new(Board::default());
        board
            .borrow_mut()
            .apply("configure", &json!({ "maxTasks": 3 }))
            .map_err(board_error)?;
        let mut states = Vec::new();
        for step in array(field(record, "steps")) {
            scenario.command.replace(step.clone());
            let input = field(step, "input");
            let request = json!({ "actor": field(step, "actor"), "input": input, "lead": "lead",
                "create": input.get("action").is_none() });
            let result = board_driver::change(&board, request, &host, &AbortSignal::default())
                .await
                .unwrap_or_else(board_fault);
            states.push(json!({ "result": result, "tasks": board.borrow_mut()
                .apply("list", &Value::Null).map_err(board_error)? }));
        }
        assert_eq!(
            json!({ "states": states, "events": *scenario.events.borrow() }),
            *field(record, "expected")
        );
    }
    Ok(())
}

#[test]
fn replays_typescript_result_pages() -> TestResult {
    let fixtures: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/result-page.json"))?;
    for record in array(&fixtures) {
        let member = field(record, "member");
        let actual = array(field(record, "pages"))
            .iter()
            .map(|input| match page(member, input) {
                Ok(value) => json!({ "value": value }),
                Err(error) => json!({ "error": { "name": error.name, "message": error.message } }),
            })
            .collect::<Vec<_>>();
        assert_eq!(json!(actual), *field(record, "expected"));
    }
    Ok(())
}

fn page(member: &Value, input: &Value) -> Result<Value, Fault> {
    let args = dispatch("teamResultPageParse", &Value::Null, &mut |key, _| {
        Ok(match key {
            "keys" => json!(
                input
                    .as_object()
                    .into_iter()
                    .flat_map(|fields| fields.keys())
                    .collect::<Vec<_>>()
            ),
            _ => field(input, key).clone(),
        })
    })?;
    if field(&args, "target") != field(member, "name") {
        return Err(Fault::new(
            "Error",
            format!(
                "unknown A2A member '{}'",
                field(&args, "target").as_str().unwrap_or_default()
            ),
        ));
    }
    let mut metadata = member.as_object().cloned().unwrap_or_default();
    let outcome = metadata.shift_remove("outcome").unwrap_or_default();
    let serialized = outcome.get("structured").map(Value::to_string);
    let mut result = dispatch(
        "teamResultPage",
        &json!({ "args": args, "member": metadata,
        "serialized": serialized, "outcome": outcome }),
        &mut |_, _| Ok(Value::Null),
    )?;
    if let Some(result) = result.get_mut("result").and_then(Value::as_object_mut)
        && result.shift_remove("retainStructured") == Some(json!(true))
    {
        result.insert("structured".into(), field(&outcome, "structured").clone());
    }
    Ok(result)
}

#[test]
fn replays_typescript_result_receipts() -> TestResult {
    let fixtures: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/receipts.json"))?;
    for record in array(&fixtures) {
        let mut ledger = Receipts::default();
        let actual = array(field(record, "steps"))
            .iter()
            .map(|step| -> TestResult<Value> { Ok(serde_json::from_str(&ledger.apply(&step.to_string())?)?) })
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(json!(actual), *field(record, "expected"));
    }
    Ok(())
}

fn board_fault(error: Value) -> Value {
    json!({ "name": field(&error, "name"), "message": field(&error, "message"),
        "code": field(&error, "code"), "same": field(&error, "same") == true })
}

#[test]
fn replays_typescript_coordination_schedules() -> TestResult {
    let fixtures: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/coordination.json"))?;
    for record in array(&fixtures) {
        let mut replay = CoordinationReplay::default();
        let actual = array(field(record, "steps"))
            .iter()
            .map(|step| replay.step(step))
            .collect::<Vec<_>>();
        assert_eq!(json!(actual), *field(record, "expected"));
    }
    Ok(())
}

#[derive(Default)]
struct CoordinationReplay {
    graph: RefCell<ai_agent_sdk::core::interop::WaitGraph>,
    held: Vec<Option<Value>>,
}

impl CoordinationReplay {
    fn step(&mut self, step: &Value) -> Value {
        let mut lookups = Vec::new();
        let result = match field(step, "op").as_str() {
            Some("wait") => self.begin(step, &mut lookups),
            Some("release") => self.release(step),
            _ => {
                self.held.push(None);
                coordination::command(&self.graph, "clear", &Value::Null, &mut |_, _| Ok(Value::Null))
            }
        };
        let error = result.err().map(|error| {
            json!({ "name": field(&error, "name"),
            "message": field(&error, "message"), "code": field(&error, "code") })
        });
        json!({ "lookups": lookups, "error": error })
    }

    fn begin(&mut self, step: &Value, lookups: &mut Vec<Value>) -> Result<Value, Value> {
        let input = json!({ "sender": field(step, "from"), "targets": field(step, "targets") });
        let result = coordination::command(&self.graph, "begin", &input, &mut |_, target| {
            lookups.push(target.clone());
            if target == "missing" {
                return Err(json!({ "name": "Error", "message": "missing fixture member" }));
            }
            Ok(Value::Null)
        });
        self.held.push(result.as_ref().ok().map(|_| input));
        result
    }

    fn release(&mut self, step: &Value) -> Result<Value, Value> {
        let index = field(step, "step")
            .as_u64()
            .and_then(|index| usize::try_from(index).ok());
        let command = index.and_then(|index| self.held.get_mut(index)).and_then(Option::take);
        self.held.push(None);
        command.map_or(Ok(Value::Null), |input| {
            coordination::command(&self.graph, "end", &input, &mut |_, _| Ok(Value::Null))
        })
    }
}

#[test]
fn replays_typescript_defined_team_composition() -> TestResult {
    let fixtures: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/composed.json"))?;
    for record in array(&fixtures) {
        let mut host = ComposedReplay {
            source: array(field(record, "members")),
            attached: Vec::new(),
            live: Vec::new(),
        };
        let result = dispatch("teamCompose", &Value::Null, &mut |effect, payload| {
            host.call(effect, &payload)
        });
        let names = if result.is_ok() {
            host.live.iter().filter_map(|member| member.get(0)).collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let error = result
            .err()
            .map(|error| json!({ "name": error.name, "message": error.message, "same": error.handle == Some(12) }));
        assert_eq!(
            json!({ "attached": host.attached, "live": host.live, "names": names, "error": error }),
            *field(record, "expected")
        );
    }
    Ok(())
}

struct ComposedReplay<'a> {
    source: &'a [Value],
    attached: Vec<Value>,
    live: Vec<Value>,
}

impl ComposedReplay<'_> {
    fn call(&mut self, effect: &str, payload: &Value) -> Result<Value, Fault> {
        match effect {
            "members" => Ok(json!(self.source.len())),
            "lead" => Ok(json!(field(self.member(payload)?, "role") == "lead")),
            "team" => Ok(Value::Null),
            "identity" => {
                let member = self.member(payload)?;
                Ok(
                    json!({ "name": member.get("name").unwrap_or_else(|| field(member, "id")),
                    "role": field(member, "role") }),
                )
            }
            "attach" => self.attach(payload),
            "detach" => {
                self.live.retain(|member| member.get(0) != Some(payload));
                Ok(Value::Null)
            }
            _ => Err(Fault::new("Error", "Unexpected composition callback")),
        }
    }

    fn attach(&mut self, payload: &Value) -> Result<Value, Fault> {
        let member = json!([field(payload, "name"), field(payload, "role")]);
        self.attached.push(member.clone());
        if field(self.member(field(payload, "index"))?, "fail") == true {
            return Err(Fault {
                handle: Some(12),
                ..Fault::new("Error", "compose failed")
            });
        }
        self.live.push(member);
        Ok(Value::Null)
    }

    fn member(&self, input: &Value) -> Result<&Value, Fault> {
        input
            .as_u64()
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| self.source.get(index))
            .ok_or_else(|| Fault::new("Error", "Unexpected fixture member index"))
    }
}
