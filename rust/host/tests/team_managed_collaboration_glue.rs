use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, Host, bridge::policy::Fault},
        team::{Roster, dispatch, worker},
    },
};
use serde_json::{Value, json};
use std::{error::Error, io};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

#[tokio::test(flavor = "current_thread")]
async fn replays_shared_peer_credit_and_wake_delivery() -> TestResult {
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/team/managed-collaboration-glue.json"
    ))?;
    let mut state = Roster::new("collaboration".to_owned(), 3.0);
    command(
        &mut state,
        json!({"op": "managedCollaborationInit", "lead": "lead", "limit": 1}),
    )?;
    for name in ["lead", "alice", "bob"] {
        command(&mut state, json!({"op": "managedCollaborationAttach", "name": name}))?;
    }
    let first = reserve(&mut state, "alice", "bob")?;
    assert_eq!(first, json!({ "used": 1, "limit": 1, "exhausted": false }));
    let delivery = dispatch(
        "teamDelivery",
        &json!({ "kind": "local", "same": false }),
        &mut |kind, _| match kind {
            "delivery" => Ok(json!("wakeup")),
            _ => Err(Fault::new("Error", "unexpected delivery effect")),
        },
    )
    .map_err(|fault| io::Error::other(fault.message))?;
    let epoch = command(&mut state, json!({ "op": "managedCollaborationEpoch" }))?;
    let host = TokioHost::new()?
        .with_callback("delivery", async |payload, _| Ok(payload))
        .with_callback("checkSignal", async |_, _| Ok(Value::Null))
        .with_callback("epoch", async move |_, _| Ok(epoch.clone()))
        .with_callback("members", async |_, _| Ok(Value::Null));
    let sent = host
        .call(
            "delivery",
            json!({ "target": "bob", "status": "accepted", "delivery": delivery }),
            &AbortSignal::default(),
        )
        .await?;
    let result = worker::run(&host, "collaborationJoin").await;
    assert_eq!(result, Ok(Value::Null));
    let reply = reserve(&mut state, "bob", "alice")?;
    assert_eq!(reply, json!({ "used": 1, "limit": 1, "exhausted": true }));
    assert_eq!(expected.get("sent"), Some(&sent));
    assert_eq!(
        expected.get("peerMessages"),
        Some(&json!([{ "sender": "alice", "target": "bob", "delivery": delivery }]))
    );
    assert_eq!(expected.pointer("/capped/code"), Some(&json!("TEAM_PEER_TURN_LIMIT")));
    assert_eq!(expected.get("bobTurns"), Some(&json!(2)));
    Ok(())
}

fn reserve(roster: &mut Roster, from: &str, to: &str) -> TestResult<Value> {
    command(
        roster,
        json!({ "op": "managedCollaborationReserve", "name": from, "target": to }),
    )
}

fn command(roster: &mut Roster, command: Value) -> TestResult<Value> {
    let response: Value = serde_json::from_str(&roster.apply(&command.to_string())?)?;
    response
        .get("value")
        .cloned()
        .ok_or_else(|| format!("roster reply: {response}").into())
}
