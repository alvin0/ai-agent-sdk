use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_loop::slot,
        io::{AbortSignal, HostError, Value},
        scheduling::ToolAdmission,
        tool::parallel,
    },
};
use serde::Deserialize;
use serde_json::json;
use std::{cell::RefCell, collections::VecDeque, error::Error, rc::Rc};

#[derive(Deserialize)]
struct Recording {
    seed: u32,
    modes: Vec<bool>,
    log: Vec<String>,
    dispatched: u32,
    declined: u32,
    budgeted: u32,
}

struct Fixture {
    modes: Vec<bool>,
    parallel: VecDeque<SlotFixture>,
    admission: ToolAdmission,
    log: Vec<String>,
}

struct SlotFixture {
    index: u64,
    dispatched: bool,
    declined: bool,
    authorized: bool,
    reserved: bool,
}

impl SlotFixture {
    fn new(index: u64) -> Self {
        Self {
            index,
            dispatched: false,
            declined: false,
            authorized: false,
            reserved: false,
        }
    }

    fn effect(&mut self, operation: &str, fixture: &mut Fixture) -> Result<Value, HostError> {
        let index = self.index;
        Ok(match operation {
            "callerAborted" | "aborted" | "recover" => Value::Bool(false),
            "open" | "restrict" | "declineReason" | "beginStage" | "closeProgram" | "render" | "bound" | "snapshot"
            | "endSpan" | "appendContext" => Value::Null,
            "hasAuthorization" => json!(self.authorized),
            "awaitStage" => Value::Bool(true),
            "preflight" => json!({ "exempt": false, "program": false }),
            "reserve" => {
                self.reserved = fixture.admission.reserve(false);
                json!(self.reserved)
            }
            "budgetStop" => json!("tool-calls"),
            "decline" => {
                self.declined = true;
                Value::Null
            }
            "launch" => {
                self.dispatched = true;
                self.authorized = true;
                fixture.log.push(format!("start:{index}"));
                Value::Null
            }
            "release" => {
                if self.reserved {
                    fixture.admission.settle(false, self.dispatched);
                }
                Value::Null
            }
            "publish" => {
                fixture.log.push(format!("result:{index}:{}", self.declined));
                Value::Null
            }
            "summary" => json!({ "dispatched": self.dispatched, "declined": self.declined }),
            _ => return Err(HostError::Other(format!("Unexpected slot effect {operation}"))),
        })
    }

    async fn drive(
        self,
        fixture: &Rc<RefCell<Fixture>>,
        exclusive: bool,
        commit: bool,
    ) -> Result<(Self, Value), HostError> {
        let owner = Rc::new(RefCell::new(self));
        let mut host = TokioHost::new()?;
        for operation in [
            "open",
            "callerAborted",
            "aborted",
            "restrict",
            "recover",
            "preflight",
            "declineReason",
            "reserve",
            "budgetStop",
            "decline",
            "beginStage",
            "awaitStage",
            "launch",
            "release",
            "closeProgram",
            "hasAuthorization",
            "render",
            "bound",
            "snapshot",
            "publish",
            "endSpan",
            "appendContext",
            "summary",
        ] {
            let (owner, fixture) = (owner.clone(), fixture.clone());
            host = host.with_callback(operation, async move |_, _| {
                owner.borrow_mut().effect(operation, &mut fixture.borrow_mut())
            });
        }
        let input = json!({ "exclusive": exclusive, "commit": commit, "teardown": 1000 });
        let result = slot::run(&host, &input, &AbortSignal::default())
            .await
            .map_err(HostError::Callback)?;
        drop(host);
        let owner = Rc::try_unwrap(owner).map_err(|_| HostError::Other("Leaked slot callback".into()))?;
        Ok((owner.into_inner(), result))
    }
}

async fn effect(fixture: &Rc<RefCell<Fixture>>, operation: &str, input: &Value) -> Result<Value, HostError> {
    let index = input.as_u64().unwrap_or_default();
    match operation {
        "prepare" => {
            let mut fixture = fixture.borrow_mut();
            fixture.log.push(format!("prepare:{index}"));
            Ok(
                match usize::try_from(index).ok().and_then(|index| fixture.modes.get(index)) {
                    Some(true) => json!(2),
                    Some(false) => json!(1),
                    None => Value::Null,
                },
            )
        }
        "beginSegment" => Ok(Value::Null),
        "exclusive" => SlotFixture::new(index)
            .drive(fixture, true, false)
            .await
            .map(|(_, result)| result),
        "start" => {
            let (slot, _) = SlotFixture::new(index).drive(fixture, false, false).await?;
            fixture.borrow_mut().parallel.push_back(slot);
            Ok(Value::Null)
        }
        "commit" => {
            let slot = fixture
                .borrow_mut()
                .parallel
                .pop_front()
                .ok_or_else(|| HostError::Other("Missing scheduled slot".into()))?;
            slot.drive(fixture, false, true).await.map(|(_, result)| result)
        }
        _ => Err(HostError::Other(format!("Unexpected schedule effect {operation}"))),
    }
}

fn schedule_host(fixture: &Rc<RefCell<Fixture>>) -> Result<TokioHost, HostError> {
    let mut host = TokioHost::new()?;
    for operation in ["prepare", "beginSegment", "exclusive", "start", "commit"] {
        let fixture = fixture.clone();
        host = host.with_callback(operation, async move |value, _| {
            effect(&fixture, operation, &value).await
        });
    }
    Ok(host)
}

#[tokio::test(flavor = "current_thread")]
async fn replays_seeded_typescript_schedules() -> Result<(), Box<dyn Error>> {
    let recordings: Vec<Recording> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/loop-schedule/typescript.json"
    ))?;
    assert_eq!(recordings.len(), 3);
    for record in recordings {
        let total = u32::try_from(record.modes.len())?;
        let fixture = Rc::new(RefCell::new(Fixture {
            modes: record.modes,
            parallel: VecDeque::new(),
            admission: ToolAdmission::new(f64::from(4 + record.seed % 3)),
            log: Vec::new(),
        }));
        let host = schedule_host(&fixture)?;
        let plan = parallel::Schedule {
            total,
            limit: f64::from(2 + record.seed % 2),
            drain_in_rust: true,
        };
        let result = parallel::schedule(&host, &AbortSignal::default(), plan).await?;
        let fixture = fixture.borrow();
        assert_eq!(fixture.log, record.log);
        assert_eq!(result.get("dispatched"), Some(&json!(record.dispatched)));
        assert_eq!(result.get("declined"), Some(&json!(record.declined)));
        assert_eq!(fixture.admission.budgeted(), f64::from(record.budgeted));
    }
    Ok(())
}
