use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{HostError, Value},
        team::{dispatch, worker},
    },
};
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    error::Error,
    rc::Rc,
};

#[tokio::test]
async fn replays_cancelled_setup_and_retry() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/team/managed-spawn-setup.json"
    ))?;
    let name = fixture.get("retry").and_then(Value::as_str).ok_or("missing retry")?;
    let slot = Rc::new(Cell::new(true));
    let names = Rc::new(RefCell::new(Vec::<Value>::new()));
    let workers = Rc::new(RefCell::new(Vec::<Value>::new()));
    let marker = json!({ "handle": 8, "name": "AbortError", "message": "cancel setup" });
    let host = replay_host(
        Rc::clone(&slot),
        [Rc::clone(&names), Rc::clone(&workers)],
        name,
        &marker,
    )?;
    let Err(full) = dispatch(
        "teamManagedCanSpawn",
        &json!({ "name": "other", "capacity": true }),
        &mut |effect, _| {
            Ok(match effect {
                "busy" => json!(u8::from(slot.get())),
                "limit" => json!(1),
                _ => json!(false),
            })
        },
    ) else {
        return Err("a second setup must not consume the occupied slot".into());
    };
    assert_eq!(fixture.get("capacity"), Some(&json!(full.message)));
    let Err(rejection) = worker::run(&host, "spawn").await else {
        return Err("expected first setup cancellation".into());
    };
    assert_eq!(fixture.get("preservedReason"), Some(&json!(rejection == marker)));
    assert!(!slot.get());
    assert_eq!(fixture.get("afterAbort"), Some(&json!(*workers.borrow())));
    slot.set(true);
    worker::run(&host, "spawn").await.map_err(|error| error.to_string())?;
    assert_eq!(fixture.get("names"), Some(&json!(*names.borrow())));
    assert_eq!(fixture.get("retry"), workers.borrow().last());
    assert!(!slot.get());
    Ok(())
}

type Record = Rc<RefCell<Vec<Value>>>;

fn replay_host(
    slot: Rc<Cell<bool>>,
    recorded: [Record; 2],
    name: &str,
    marker: &Value,
) -> Result<TokioHost, Box<dyn Error>> {
    let [names, workers] = recorded;
    let name = name.to_owned();
    let registered = name.clone();
    let marker = marker.clone();
    let mut host = TokioHost::new()?
        .with_callback("define", async move |_, _| {
            let mut names = names.borrow_mut();
            names.push(json!(name));
            if names.len() == 1 {
                Err(HostError::Callback(marker.clone()))
            } else {
                Ok(Value::Null)
            }
        })
        .with_callback("register", async move |_, _| {
            workers.borrow_mut().push(json!(registered));
            Ok(Value::Null)
        })
        .with_callback("finishPreparing", async move |_, _| {
            slot.set(false);
            Ok(Value::Null)
        });
    for effect in [
        "spawnFailed",
        "drain",
        "sessionOptions",
        "deliver",
        "objective",
        "held",
        "startWorker",
        "accepted",
    ] {
        host = host.with_callback(effect, async |_, _| Ok(json!(false)));
    }
    Ok(host)
}
