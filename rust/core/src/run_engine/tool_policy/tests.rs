use super::{Callback, Effect, Epoch, Fault, Gate, Receipt};
use crate::run_engine::tool_batch::HostValueId;
use serde_json::json;

fn receipt(value: serde_json::Value) -> Result<Receipt, Box<dyn std::error::Error>> {
    Ok(serde_json::from_value(value)?)
}

#[test]
fn replacement_restarts_before_and_rejects_the_previous_epoch() -> Result<(), Box<dyn std::error::Error>> {
    let callbacks: Vec<Callback> = serde_json::from_value(json!([
        { "id": 0, "before": true, "permission": true, "denied": false },
    ]))?;
    let initial: HostValueId = serde_json::from_value(json!(6))?;
    let mut gate = Gate::new("lookup".into(), initial, callbacks, false);
    assert!(matches!(gate.start(), Ok(Effect::Invoke { epoch: Epoch(1), args, .. }) if args == initial));

    let asks = receipt(json!({
        "kind": "return", "epoch": 1, "invocation": 0,
        "verdict": { "kind":"decision", "value": { "kind":"ask", "reason":"review" } },
    }))?;
    assert!(matches!(gate.resume(asks), Ok(Effect::Permission { args, .. }) if args == initial));

    let replaces = receipt(json!({
        "kind": "permission", "answer": { "decision": "allow", "updatedArgs": 8 },
    }))?;
    let revised: HostValueId = serde_json::from_value(json!(8))?;
    assert!(
        matches!(gate.resume(replaces), Ok(Effect::Invoke { epoch: Epoch(2), args, review: true, .. })
        if args == revised)
    );

    let stale = receipt(json!({
        "kind": "return", "epoch": 1, "invocation": 0,
        "verdict": { "kind":"decision", "value": { "kind":"deny", "reason":"old review" } },
    }))?;
    assert!(matches!(gate.resume(stale), Err(Fault::StaleEpoch)));

    let approved = receipt(json!({
        "kind": "return", "epoch": 2, "invocation": 0,
        "verdict": { "kind":"decision", "value": { "kind":"allow" } },
    }))?;
    assert!(matches!(gate.resume(approved), Ok(Effect::Dispatch { args }) if args == revised));
    Ok(())
}

fn hooked_gate() -> Result<Gate, Box<dyn std::error::Error>> {
    use crate::run_engine::lifecycle_hooks::{dispatch::Registry, work::Run};
    let metadata = serde_json::from_value(json!([
        { "registration": { "id": 0, "event": "PreToolUse", "onFailure": "block", "background": false } },
        { "registration": { "id": 1, "event": "PermissionRequest", "onFailure": "block", "background": false } }
    ]))?;
    let registry = Registry::capture(metadata).map_err(|_| "invalid fixture")?;
    let lifecycle = Run::new(registry.into(), Default::default(), ("run", "session"));
    let mut gate = Gate::new("read".into(), serde_json::from_value(json!(3))?, vec![], false);
    gate.attach_hooks(lifecycle.tool_hooks("read").ok_or("missing callbacks")?);
    Ok(gate)
}

#[test]
fn hook_receipts_follow_the_selected_stage() -> Result<(), Box<dyn std::error::Error>> {
    let mut gate = hooked_gate()?;
    assert!(matches!(gate.start(), Ok(Effect::Hook { .. })));
    assert!(matches!(
        gate.resume(Receipt::HookParsed { args: None }),
        Err(Fault::HookOrder)
    ));
    let mut gate = hooked_gate()?;
    assert!(matches!(gate.start(), Ok(Effect::Hook { .. })));
    let ask = receipt(json!({"kind":"hook","reply":{"receipts":[
        {"id":0,"result":{"kind":"returned","output":{"decision":"ask"}}}
    ]}}))?;
    assert!(matches!(gate.resume(ask), Ok(Effect::Hook { .. })));
    let wrong = receipt(json!({"kind":"hook","reply":{"receipts":[
        {"id":0,"result":{"kind":"returned","output":{"decision":"allow"}}}
    ]}}))?;
    assert!(matches!(gate.resume(wrong), Err(Fault::HookOrder)));
    Ok(())
}
