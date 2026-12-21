use ai_agent_sdk::{
    TokioHost,
    core::{
        interop::{ManagedBatchState, ManagedSpawnOrder},
        io::{AbortSignal, Host, HostError, Value},
        team::{dispatch, worker},
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, rc::Rc};

#[derive(Default)]
struct Close {
    trace: Vec<&'static str>,
    status: &'static str,
}

impl Close {
    fn effect(&mut self, name: &str, input: &Value) -> Result<Value, HostError> {
        match name {
            "begin" => {
                self.trace.push("abort");
                return Ok(json!({ "status": self.status, "timeout": 1000 }));
            }
            "cancel" => self.trace.push("cancel"),
            "running" | "draining" => return Ok(json!(false)),
            "settle" => self.trace.push("settle"),
            "publish" => {
                self.status = "closed";
                self.trace.extend(["settle", "slot"]);
                if input.get("cancelled") == Some(&Value::Bool(true)) {
                    self.trace.push("cancelled/close boundary");
                }
            }
            "detach" => self.trace.push("detach"),
            "releaseDependents" => self.trace.push("dependents"),
            "wait" | "closeSession" => {}
            _ => return Err(HostError::Other(format!("Unexpected managed close effect {name}"))),
        }
        Ok(Value::Null)
    }
}

#[tokio::test]
async fn replays_managed_close_on_tokio_host() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/managed-close.json"))?;
    let close = Rc::new(RefCell::new(Close {
        status: "running",
        ..Close::default()
    }));
    let mut host = TokioHost::new()?;
    for name in [
        "begin",
        "cancel",
        "running",
        "draining",
        "settle",
        "publish",
        "detach",
        "releaseDependents",
        "wait",
        "closeSession",
    ] {
        let close = Rc::clone(&close);
        host = host.with_callback(name, async move |input, _| close.borrow_mut().effect(name, &input));
    }
    let previous = worker::run(&host, "close").await.map_err(|error| error.to_string())?;
    let close = close.borrow();
    assert_eq!(
        fixture,
        json!({ "previous": previous, "status": close.status, "trace": close.trace })
    );
    Ok(())
}

#[tokio::test]
async fn replays_managed_fifo_on_tokio_host() -> Result<(), Box<dyn Error>> {
    let fixtures: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/team/managed-schedules.json"
    ))?;
    for fixture in fixtures {
        let names = fixture
            .get("names")
            .and_then(Value::as_array)
            .ok_or("missing worker names")?;
        let [first, second, middle, last] = names.as_slice() else {
            return Err("invalid managed fixture".into());
        };
        check_admission(&fixture, first, second)?;
        let (mut queue, mut coverage) = (ManagedSpawnOrder::default(), ManagedBatchState::default());
        for slot in 0..4 {
            coverage.assign(slot)?;
        }
        let b = queue.enqueue()?;
        let c = queue.enqueue()?;
        let d = queue.enqueue()?;
        assert!(queue.cancel(c));
        coverage.update(2, 5, false)?;
        let stopped = format!("item-{}", middle.as_str().unwrap_or_default());
        assert_eq!(
            fixture.get("stopped"),
            Some(&json!({
                "completed": 0, "failed": [], "pending": [], "deficit": [stopped],
            }))
        );

        let starts = Rc::new(RefCell::new(Vec::new()));
        let host = recording_host(Rc::clone(&starts))?;
        assert_eq!(coverage.view()?, vec![0, 0, 3, 0, 1, 3, 2]);
        let deficit = middle.as_str().ok_or("invalid cancelled worker")?;
        assert_eq!(
            fixture.pointer("/stopped/deficit"),
            Some(&json!([format!("item-{deficit}")]))
        );
        let signal = AbortSignal::default();
        host.call("begin", first.clone(), &signal).await?;
        for (id, target) in [(b, second), (d, last)] {
            assert_eq!(queue.shift(1.0), f64::from(id));
            host.call("begin", target.clone(), &signal).await?;
        }
        assert_eq!(queue.shift(1.0), 0.0);
        assert_eq!(fixture.get("started"), Some(&json!(*starts.borrow())));
    }
    Ok(())
}

fn check_admission(fixture: &Value, first: &Value, second: &Value) -> Result<(), Box<dyn Error>> {
    let mut names = [first, second].into_iter();
    let admitted = dispatch("teamManagedBatchReserve", &json!(2), &mut |name, _| {
        Ok(match name {
            "maxWorkers" => json!(1),
            "maxQueued" => json!(4),
            "queued" | "busy" => json!(0),
            "resolve" => names.next().cloned().unwrap_or_default(),
            _ => Value::Null,
        })
    })?;
    let plan = admitted.as_array().ok_or("invalid reservation plan")?;
    let observed = [first, second]
        .into_iter()
        .zip(plan)
        .map(|(name, queued)| json!({ "target": name, "status": if *queued == true { "queued" } else { "running" } }))
        .collect::<Vec<_>>();
    assert_eq!(fixture.get("admitted"), Some(&json!(observed)));
    Ok(())
}

fn recording_host(starts: Rc<RefCell<Vec<Value>>>) -> Result<TokioHost, Box<dyn Error>> {
    Ok(TokioHost::new()?.with_callback("begin", async move |input, _| {
        starts.borrow_mut().push(input);
        Ok(Value::Null)
    }))
}
