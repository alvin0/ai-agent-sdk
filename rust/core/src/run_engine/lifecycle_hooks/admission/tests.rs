use super::{Admission, Fault, Registry, Session, session};
use crate::run_engine::EffectId;
use serde_json::{Value, json};

fn startup_registry() -> Result<Registry, Box<dyn std::error::Error>> {
    let combined = |id, event| {
        json!({
            "registration": { "id": id, "event": event, "onFailure": "block", "background": false },
        })
    };
    Registry::capture(serde_json::from_value(json!([
        combined(0, "SessionStart"),
        combined(1, "UserPromptSubmit")
    ]))?)
    .map_err(|fault| format!("{fault:?}").into())
}

fn reply(id: u32, output: Value) -> Result<super::Reply, serde_json::Error> {
    serde_json::from_value(json!({
        "receipts": [{ "id": id, "result": {"kind": "returned", "output": output} }],
    }))
}

#[test]
fn startup_then_prompt_rewrite_preserves_the_surrounding_blocks() -> Result<(), Box<dyn std::error::Error>> {
    let registry = startup_registry()?;
    let prepare_message = |blocks| {
        serde_json::from_value(json!({
            "role": "user", "source": {"kind": "user"}, "content": blocks,
        }))
    };
    let text = |value| json!({ "type": "text", "text": value });
    let retained = json!({ "type": "image", "source": { "kind": "url", "url": "https://example.test/image" } });
    let original = vec![retained.clone(), text("old"), retained.clone(), text("more")];
    let mut session = Session::default();
    let prepare = session.prepare(
        session::Route {
            provider: "offline".into(),
            model: "gpt-6-luna".into(),
        },
        (None, false),
    );
    let mut admission = Admission::new(prepare, Some(prepare_message(original)?));
    let mut lane = |id| admission.next(&mut session, &registry, (EffectId(id), std::collections::VecDeque::new));
    let request = serde_json::to_value(lane(7).map_err(|fault| format!("{fault:?}"))?)?;
    assert_eq!(request.pointer("/payload/intent/source"), Some(&json!("startup")));
    assert!(matches!(lane(8), Err(Fault::ReceiptOrder)));
    assert!(matches!(
        admission.settle(&mut session, &registry, (EffectId(8), reply(0, json!({}))?)),
        Err(Fault::ReceiptOrder)
    ));
    admission
        .settle(
            &mut session,
            &registry,
            (EffectId(7), reply(0, json!({"additionalContext": "start context"}))?),
        )
        .map_err(|fault| format!("{fault:?}"))?;
    let request = serde_json::to_value(
        admission
            .next(&mut session, &registry, (EffectId(8), std::collections::VecDeque::new))
            .map_err(|fault| format!("{fault:?}"))?,
    )?;
    assert_eq!(request.pointer("/payload/prompt"), Some(&json!("old\nmore")));
    admission
        .settle(
            &mut session,
            &registry,
            (EffectId(8), reply(1, json!({"updatedPrompt": "new"}))?),
        )
        .map_err(|fault| format!("{fault:?}"))?;
    assert!(
        admission
            .next(&mut session, &registry, (EffectId(9), std::collections::VecDeque::new))
            .map_err(|fault| format!("{fault:?}"))?
            .is_none()
    );
    let (message, delivery) = admission.finish();
    assert_eq!(delivery.additional_context, ["start context"]);
    assert_eq!(
        serde_json::to_value(message)?.get("content"),
        Some(&Value::Array(vec![retained.clone(), text("new"), retained,]))
    );
    Ok(())
}
