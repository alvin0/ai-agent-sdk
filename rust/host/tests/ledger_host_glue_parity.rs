use ai_agent_sdk::{
    TokioHost,
    core::{
        accounting::{
            lifecycle::RunLifecycle,
            policy::{TerminalDelivery, terminal_delivery},
        },
        agent_policy::dispatch,
        io::{AbortSignal, Host},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, rc::Rc};

#[tokio::test(flavor = "current_thread")]
async fn replays_ledger_terminal_delivery() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/accounting/ledger-host.json"
    ))?;
    for mode in ["operational", "reliable", "audit"] {
        let replay = finalize(mode)?;
        let audit_failed = finish_checkpoint(mode, &replay).await?;
        assert_eq!(
            Some(&json!(replay.calls.borrow().as_slice())),
            fixture.pointer(&format!("/{mode}/calls"))
        );
        assert_eq!(
            Some(&json!(audit_failed)),
            fixture.pointer(&format!("/{mode}/auditFailed"))
        );
        assert_eq!(
            Some(replay.status.as_str()),
            fixture.pointer(&format!("/{mode}/status")).and_then(Value::as_str)
        );
        assert_eq!(
            Some(replay.missing.as_str()),
            fixture
                .pointer(&format!("/{mode}/errors/0/message"))
                .and_then(Value::as_str)
        );
    }
    Ok(())
}

struct Terminal {
    checkpoint: bool,
    missing: String,
    status: String,
    calls: Rc<RefCell<Vec<Value>>>,
}

fn finalize(mode: &str) -> Result<Terminal, Box<dyn Error>> {
    let mut lifecycle = RunLifecycle::default();
    let turn = lifecycle.record_operation();
    lifecycle.end_operation(turn, "success");
    let tool = lifecycle.record_operation();
    let mut replay = Terminal {
        checkpoint: false,
        missing: String::new(),
        status: String::new(),
        calls: Rc::new(RefCell::new(vec![
            event("capture", "sdk.agent.run", "start", Value::Null),
            event("capture", "sdk.agent.turn", "start", Value::Null),
            event("capture", "sdk.agent.turn", "end", json!("success")),
            event("capture", "sdk.tool.call", "start", Value::Null),
        ])),
    };
    let route = dispatch("ledgerFinalize", &json!(mode), &mut |effect, payload| {
        match effect {
            "close" => lifecycle.close(),
            "unfinished" if lifecycle.close_open_operation(tool) => return Ok(json!(["tool", "parity-tool"])),
            "missing" => {
                replay.missing = payload.as_str().unwrap_or_default().into();
                replay.calls.borrow_mut().push(event(
                    "capture",
                    "sdk.tool.call",
                    "end",
                    json!(lifecycle.operation_status(tool)),
                ));
            }
            "end" => replay.status = lifecycle.final_status("success").into(),
            "capture" => replay
                .calls
                .borrow_mut()
                .push(event("capture", "sdk.agent.run", "end", json!(replay.status))),
            _ => {}
        }
        Ok(Value::Null)
    })?;
    replay.checkpoint = route == true;
    Ok(replay)
}

async fn finish_checkpoint(mode: &str, replay: &Terminal) -> Result<bool, Box<dyn Error>> {
    if !replay.checkpoint {
        return Ok(false);
    }
    let calls = Rc::clone(&replay.calls);
    let host = TokioHost::new()?.with_callback("ledgerCheckpoint", async move |status, _| {
        calls
            .borrow_mut()
            .push(event("checkpoint", "sdk.agent.run", "end", status));
        Ok(json!({"accepted": true, "durable": false}))
    });
    let receipt = host
        .call("ledgerCheckpoint", json!(replay.status), &AbortSignal::default())
        .await?;
    let terminal = terminal_delivery(
        receipt.get("accepted") == Some(&Value::Bool(true)),
        receipt.get("durable") == Some(&Value::Bool(true)),
        mode == "audit",
    );
    Ok(terminal == TerminalDelivery::AuditFailed)
}

fn event(channel: &str, name: &str, phase: &str, status: Value) -> Value {
    json!([true, channel, name, phase, status])
}
