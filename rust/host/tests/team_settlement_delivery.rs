use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{HostError, bridge::policy::Fault},
        team::{dispatch, worker},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, io, rc::Rc};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;
type Trace = Rc<RefCell<Vec<Value>>>;

#[tokio::test(flavor = "current_thread")]
async fn replays_managed_settlement_delivery() -> TestResult {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/team/settlement-delivery.json"
    ))?;
    for expected in cases {
        let refused = expected.get("refuseMailbox") == Some(&Value::Bool(true));
        assert_eq!(replay(refused).await?, expected);
    }
    Ok(())
}

async fn replay(refused: bool) -> TestResult<Value> {
    let trace = Trace::default();
    let delivery = Rc::new(delivery_host(refused, &trace)?);
    let host = TokioHost::new()?
        .with_callback("queue", {
            let trace = Rc::clone(&trace);
            async move |_, _| {
                trace.borrow_mut().push(json!(["release", "w"]));
                Ok(json!(false))
            }
        })
        .with_callback("flush", async move |_, _| {
            worker::run(delivery.as_ref(), "settlementFlush")
                .await
                .map_err(HostError::Callback)
        })
        .with_callback("wake", {
            let trace = Rc::clone(&trace);
            async move |_, _| {
                let wake = dispatch("teamSettlementWake", &Value::Null, &mut |kind, _| match kind {
                    "leadDriven" => Ok(json!(true)),
                    "aborted" | "running" | "disabled" => Ok(json!(false)),
                    _ => Err(Fault::new("Error", "unexpected settlement wake fact")),
                })
                .map_err(|fault| HostError::Other(fault.message))?;
                if wake == true {
                    trace.borrow_mut().push(json!(["wake", "lead", "settlement"]));
                }
                Ok(Value::Null)
            }
        });
    worker::run(&host, "settlementNotify")
        .await
        .map_err(|error| io::Error::other(error.to_string()))?;
    trace.borrow_mut().push(json!(["unsubscribe"]));
    let entries = trace.take();
    let revision = entries
        .iter()
        .filter(|entry| entry.get(0) == Some(&json!("publish")))
        .count();
    Ok(json!({ "refuseMailbox": refused, "trace": entries, "revision": revision, "hasPending": false }))
}

fn delivery_host(refused: bool, trace: &Trace) -> TestResult<TokioHost> {
    let report = r#"[{"worker":"w","status":"completed","text":"finding"}]"#;
    let message = dispatch(
        "teamManagedSettlementReport",
        &json!({ "results": report, "remaining": [], "following": 0 }),
        &mut |_, _| Err(Fault::new("Error", "unexpected report effect")),
    )
    .map_err(|fault| io::Error::other(fault.message))?;
    Ok(TokioHost::new()?
        .with_callback("collect", async |limit, _| {
            assert_eq!(limit, 8);
            Ok(json!(true))
        })
        .with_callback("send", {
            let trace = Rc::clone(trace);
            let message = message.clone();
            async move |_, _| {
                trace.borrow_mut().push(json!(["send", "w", "lead", "quiet", message]));
                if refused {
                    return Err(HostError::Other("mailbox refused".to_owned()));
                }
                Ok(Value::Null)
            }
        })
        .with_callback("inject", {
            let trace = Rc::clone(trace);
            async move |_, _| {
                trace.borrow_mut().push(json!(["inject", message]));
                Ok(Value::Null)
            }
        })
        .with_callback("publish", {
            let trace = Rc::clone(trace);
            async move |delivery, _| {
                trace.borrow_mut().push(json!(["publish", delivery, ["w"]]));
                Ok(Value::Null)
            }
        })
        .with_callback("defer", async |_, _| Ok(Value::Null)))
}
