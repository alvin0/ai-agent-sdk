use ai_agent_sdk::{
    TokioHost,
    core::{
        io::AbortSignal,
        team::{
            composed_runtime::{Projection, projection},
            send_remote,
        },
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, rc::Rc};

#[tokio::test(flavor = "current_thread")]
async fn replays_composed_team_remote_events() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/runtime-team.json"
    ))?;
    let events = Rc::new(RefCell::new(vec!["member-attached", "member-linked"]));
    let start = Rc::clone(&events);
    let end = Rc::clone(&events);
    let host = TokioHost::new()?
        .with_callback("remote.ready", async |_, _| Ok(Value::Null))
        .with_callback("remote.start", async move |_, _| {
            record_run(&start, "member-run-start");
            Ok(Value::Null)
        })
        .with_callback("remote.send", async |_, _| Ok(json!({"bytes": 80})))
        .with_callback("remote.succeeded", async |_, _| Ok(Value::Bool(true)))
        .with_callback("remote.finish", async move |succeeded, _| {
            record_run(&end, "member-run-end");
            end.borrow_mut().push("message-accepted");
            Ok(json!({"kind": "message", "succeeded": succeeded, "text": "after:lead", "contextId": "logger"}))
        });
    let result = send_remote(&host, 1024.0, &AbortSignal::default()).await?;
    assert_eq!(projection("member-attached"), Projection::Attached);
    assert_eq!(projection("member-linked"), Projection::Linked);
    assert_eq!(projection("message-accepted"), Projection::Message);
    assert_eq!(projection("team-timeline"), Projection::Hide);
    assert_eq!(projection("team-disposed"), Projection::Hide);
    events.borrow_mut().push("team-closed");
    assert_eq!(Some(&json!(events.borrow().as_slice())), fixture.get("events"));
    assert_eq!(Some(&result), fixture.get("result"));
    Ok(())
}

fn record_run(events: &RefCell<Vec<&'static str>>, kind: &str) {
    if let Projection::Run(kind) = projection(kind) {
        events.borrow_mut().push(kind);
    }
}
