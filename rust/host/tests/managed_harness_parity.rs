use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{HostError, Value},
        team::{dispatch, worker},
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, rc::Rc};

#[tokio::test]
async fn replays_managed_harness_admission_and_close() -> Result<(), Box<dyn Error>> {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/managed-harness.json"))?;
    let name = fixture
        .get("worker")
        .and_then(Value::as_str)
        .ok_or("missing worker")?
        .to_owned();
    let members = Rc::new(RefCell::new(Vec::<Value>::new()));
    assert_eq!(fixture.get("empty"), Some(&json!(*members.borrow())));
    let mut host = TokioHost::new()?;
    for effect in [
        "define",
        "sessionOptions",
        "register",
        "deliver",
        "objective",
        "accepted",
        "finishPreparing",
        "drain",
    ] {
        host = host.with_callback(effect, async |_, _| Ok(Value::Null));
    }
    let started = Rc::clone(&members);
    let worker_name = name.clone();
    host = host
        .with_callback("held", async |_, _| Ok(json!(false)))
        .with_callback("startWorker", async move |_, _| {
            started.borrow_mut().push(json!([worker_name, "running"]));
            Ok(Value::Null)
        });
    worker::run(&host, "spawn").await.map_err(|error| error.to_string())?;
    assert_eq!(fixture.get("active"), Some(&json!(*members.borrow())));

    let Err(fault) = dispatch(
        "teamManagedCanSpawn",
        &json!({ "name": name, "capacity": true }),
        &mut |effect, _| {
            Ok(match effect {
                "exists" => json!(!members.borrow().is_empty()),
                _ => Value::Null,
            })
        },
    ) else {
        return Err("a registered worker address must be rejected".into());
    };
    assert_eq!(fixture.get("duplicate"), Some(&json!(fault.message)));

    let host = with_close_effects(host, Rc::clone(&members));
    let previous = worker::run(&host, "close").await.map_err(|error| error.to_string())?;
    assert_eq!(fixture.get("closed"), Some(&previous));
    assert_eq!(fixture.get("retained"), Some(&json!(*members.borrow())));
    Ok(())
}

fn with_close_effects(host: TokioHost, closing: Rc<RefCell<Vec<Value>>>) -> TokioHost {
    let mut host = host
        .with_callback("begin", async |_, _| {
            Ok(json!({ "status": "running", "timeout": 1000 }))
        })
        .with_callback("detach", async move |_, _| {
            closing.borrow_mut().clear();
            Ok(Value::Null)
        });
    for effect in [
        "cancel",
        "running",
        "draining",
        "settle",
        "publish",
        "wait",
        "releaseDependents",
        "closeSession",
    ] {
        host = host.with_callback(effect, async |_, _| Ok::<_, HostError>(json!(false)));
    }
    host
}
