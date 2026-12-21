use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, HostError, Value},
        registry_topology::RegistryTopology,
        runtime::{adapter_failure_kind, close_adapter, policy::decide},
    },
};
use serde::Deserialize;
use std::{cell::Cell, error::Error};

#[derive(Deserialize)]
struct Topology {
    observations: Vec<Vec<String>>,
    providers: Vec<String>,
}

#[test]
fn replays_typescript_route_topology() -> Result<(), Box<dyn Error>> {
    let record: Topology = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/runtime/registry-routes-glue.json"
    ))?;
    let mut routes = RegistryTopology::default();
    let positions = ["", "a", "b", "c"];
    let snapshot = |routes: &RegistryTopology| {
        routes
            .ordered()
            .filter_map(|slot| positions.get(usize::try_from(slot).ok()?))
            .copied()
            .collect::<Vec<_>>()
    };
    routes.set(1, 1);
    routes.set(2, 2);
    assert_eq!(record.observations.first().ok_or("first topology")?, &snapshot(&routes));
    let admission = decide(0, |fact| -> Result<u32, Box<dyn Error>> {
        Ok(match fact {
            0 => 1,
            1 | 3 => 0,
            _ => u32::from(routes.get(1) != 0),
        })
    })?;
    assert_eq!(admission, 2);
    routes.remove(1, 0);
    routes.remove(2, 0);
    routes.set(2, 2);
    routes.set(3, 3);
    assert_eq!(
        record.observations.get(1).ok_or("replacement topology")?,
        &snapshot(&routes)
    );
    routes.remove(2, 0);
    routes.remove(3, 0);
    assert_eq!(record.providers, snapshot(&routes));
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_raw_stream_terminal_decisions() -> Result<(), Box<dyn Error>> {
    let recording: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/runtime/raw-stream-glue.json"
    ))?;
    for row in recording {
        let mode = row.get("mode").and_then(Value::as_str).ok_or("mode")?;
        match mode {
            "return" => check_close(&row).await?,
            "abort" | "failure" => {
                let events = row.get("events").and_then(Value::as_array).ok_or("events")?;
                let reason = events
                    .last()
                    .and_then(|event| event.get("reason"))
                    .ok_or("finish reason")?;
                let code = reason
                    .pointer("/failure/code")
                    .and_then(Value::as_str)
                    .ok_or("failure code")?;
                assert_eq!(
                    reason.get("kind").and_then(Value::as_str),
                    Some(adapter_failure_kind(mode == "abort", code))
                );
            }
            _ => {}
        }
    }
    Ok(())
}

async fn check_close(row: &Value) -> Result<(), Box<dyn Error>> {
    let count = std::rc::Rc::new(Cell::new(0));
    let closing = count.clone();
    let host = TokioHost::new()?.with_callback("close", async move |_, _| -> Result<Value, HostError> {
        closing.set(closing.get() + 1);
        Ok(Value::Null)
    });
    assert!(close_adapter(&host, &AbortSignal::default(), 30_000).await?);
    assert_eq!(count.get(), 1);
    let order = row.get("order").and_then(Value::as_array).ok_or("order")?;
    assert_eq!(order.last().and_then(Value::as_str), Some("close"));
    Ok(())
}
