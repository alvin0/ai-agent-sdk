use super::{Decision, Event, Fault, HookId, Receipt, Registration, resolve};

#[test]
fn completion_order_does_not_change_fail_closed_conflict_resolution() -> Result<(), Box<dyn std::error::Error>> {
    let registry: Vec<Registration> = serde_json::from_str(
        r#"[
            {"id":7,"event":"UserPromptSubmit","onFailure":"block","background":false},
            {"id":9,"event":"UserPromptSubmit","onFailure":"ignore","background":false}
        ]"#,
    )?;
    let make = |id, prompt| {
        serde_json::from_value(serde_json::json!({
            "id": id, "result": { "kind": "returned", "output": { "updatedPrompt": prompt } },
        }))
    };
    for receipts in [
        vec![make(9, "right")?, make(7, "left")?],
        vec![make(7, "left")?, make(9, "right")?],
    ] {
        let result = resolve(Event::UserPromptSubmit, &registry, &[HookId(7), HookId(9)], receipts);
        let result = result.map_err(|error| format!("invalid wave: {error:?}"))?;
        let failed = result.handled.iter().filter(|record| record.ended.error.is_some());
        assert_eq!(failed.count(), 2);
        assert!(result.prompt.is_none() && matches!(result.decision, Some((Decision::Block, _))));
    }
    let receipts: Vec<Receipt> = vec![make(7, "same")?, make(7, "same")?];
    assert!(matches!(
        resolve(Event::UserPromptSubmit, &registry, &[HookId(7), HookId(9)], receipts),
        Err(Fault::DuplicateReceipt)
    ));
    Ok(())
}

#[test]
fn a_failed_hook_is_named_by_its_id_or_its_position() -> Result<(), serde_json::Error> {
    let mut registry: Vec<Registration> = serde_json::from_str(
        r#"[
            {"id":1,"event":"PreToolUse","onFailure":"block","background":false},
            {"id":2,"event":"PostToolUse","onFailure":"block","background":false},
            {"id":3,"event":"PostToolUse","onFailure":"block","background":false}
        ]"#,
    )?;
    for (label, output, reason) in [
        (None, None, "hook PostToolUse#1 failed"),
        (Some("audit"), None, "hook audit failed"),
        (Some("audit"), Some(serde_json::json!(5)), "hook audit failed"),
    ] {
        if let Some(hook) = registry.last_mut() {
            hook.label = label.map(str::to_owned);
        }
        let threw = output.is_none();
        let receipt = serde_json::from_value(serde_json::json!({ "id": 3, "result": {
            "kind": "observed", "returned": !threw, "threw": threw, "timedOut": false, "aborted": false,
            "output": output,
        }}))?;
        let result = resolve(Event::PostToolUse, &registry, &[HookId(3)], vec![receipt]);
        assert!(matches!(result, Ok(result)
                if matches!(&result.decision, Some((Decision::Block, Some(text))) if text == reason)));
    }
    Ok(())
}
