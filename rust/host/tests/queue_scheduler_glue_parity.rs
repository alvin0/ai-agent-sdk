use ai_agent_sdk::{
    TokioHost,
    core::{
        composition::{Attempt, run_checkpoint},
        io::{AbortSignal, HostError},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, io, rc::Rc};

#[tokio::test(flavor = "current_thread")]
async fn replays_partial_queue_flush_and_retained_batch() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/queue-scheduler.json"
    ))?;
    let ids = (1..=3).map(|id| format!("{id:032}")).collect::<Vec<_>>();
    let mut batches = ids.chunks(2).map(Batch::new).collect::<serde_json::Result<Vec<_>>>()?;
    let seen = Rc::new(RefCell::new(Vec::new()));
    let first = flush(&batches, &seen).await?;
    assert_eq!(Some(&json!(first)), fixture.pointer("/steps/1/batchStatuses"));
    batches.retain(|batch| {
        batch
            .attempt
            .borrow_mut()
            .apply("current", &json!(false))
            .get("complete")
            != Some(&Value::Bool(true))
    });
    let second = flush(&batches, &seen).await?;
    assert_eq!(Some(&json!(second)), fixture.pointer("/steps/2/batchStatuses"));
    assert_eq!(Some(&json!(seen.borrow().as_slice())), fixture.get("seen"));
    Ok(())
}

struct Batch {
    ids: Value,
    attempt: Rc<RefCell<Attempt>>,
}

impl Batch {
    fn new(ids: &[String]) -> serde_json::Result<Self> {
        let config = json!({"boundary": "local-durable", "events": ids, "runs": []});
        Ok(Self {
            ids: json!(ids),
            attempt: Rc::new(RefCell::new(Attempt::new_json(&config.to_string())?)),
        })
    }
}

async fn flush(batches: &[Batch], seen: &Rc<RefCell<Vec<Value>>>) -> Result<Vec<Value>, Box<dyn Error>> {
    let mut statuses = Vec::new();
    for batch in batches {
        let seen = Rc::clone(seen);
        let ids = batch.ids.clone();
        let attempt = Rc::clone(&batch.attempt);
        let host = TokioHost::new()?.with_callback("checkpoint", async move |input: Value, _| {
            if input.get(0).is_some_and(|effect| effect == "sealed") {
                return Ok(json!(false));
            }
            seen.borrow_mut().push(ids.clone());
            let accepted = if seen.borrow().len() == 1 {
                json!([ids.get(0)])
            } else {
                ids.clone()
            };
            let report = attempt
                .borrow_mut()
                .apply("settle", &json!({"outcome": "ack", "events": accepted, "runs": []}));
            Ok(json!([["required", "local-durable"], report]))
        });
        let report = run_checkpoint(&host, &json!(1), &AbortSignal::default())
            .await
            .map_err(|fault| HostError::Other(fault.to_string()))?;
        let status = report
            .pointer("/exporters/0/delivery/status")
            .ok_or_else(|| io::Error::other("Missing row status"))?;
        statuses.push(json!([status]));
    }
    Ok(statuses)
}
