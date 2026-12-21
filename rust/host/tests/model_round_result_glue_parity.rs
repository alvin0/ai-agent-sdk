use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_loop::round,
        io::{AbortSignal, Host, Value},
        leaf::assembly::Assembly,
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, rc::Rc};

#[tokio::test]
async fn replays_sparse_text_ends_and_provider_failure() -> Result<(), Box<dyn Error>> {
    let fixture: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/agent-loop/model-round-result.json"
    ))?;
    for row in fixture {
        let broken = row.get("broken") == Some(&Value::Bool(true));
        let kind = if broken { "error" } else { "stop" };
        assert_eq!(
            round::finish(&json!({ "kind": kind, "invalid": true })),
            if broken { "provider" } else { "invalid" }
        );
        let expected = row
            .get("events")
            .and_then(Value::as_array)
            .ok_or("missing round events")?;
        let mut input = vec![
            (4, "text", "checking", "commentary"),
            (7, "text", "answer", "final-answer"),
        ];
        if broken {
            input.push((8, "tool-call", "", ""));
        }
        let text = canonical_text(&input)?;
        let actual = Rc::new(RefCell::new(Vec::<Value>::new()));
        let events = Rc::clone(&actual);
        let host = TokioHost::new()?.with_callback("emit", async move |event, _| {
            events.borrow_mut().push(event);
            Ok(Value::Null)
        });
        let signal = AbortSignal::default();
        for block in text.as_array().into_iter().flatten() {
            let index = block.get("index").ok_or("missing canonical index")?;
            let text = input
                .iter()
                .find(|(slot, _, _, _)| *index == json!(slot))
                .ok_or("unknown canonical index")?;
            host.call(
                "emit",
                json!({ "index": index, "text": text.2, "phase": text.3, "incomplete": broken }),
                &signal,
            )
            .await?;
        }
        assert!(actual.borrow().iter().eq(expected.iter().take(2)));
        let error = expected
            .get(2)
            .and_then(|span| span.get("error"))
            .ok_or("missing model span")?;
        assert_eq!(error.get("code"), broken.then(|| json!("TRANSPORT")).as_ref());
    }
    Ok(())
}

type Block = (u64, &'static str, &'static str, &'static str);

fn canonical_text(input: &[Block]) -> Result<Value, Box<dyn Error>> {
    let assembly = Assembly::default();
    for (index, tag, _, _) in input {
        assembly
            .dispatch("push", &mut |_, field| Ok(block_fact(&field, *index, tag)))
            .map_err(|error| error.message)?;
    }
    assembly
        .dispatch("textBlocks", &mut |_, tag| {
            let block = input
                .iter()
                .find(|(index, _, _, _)| tag.get("ref") == Some(&json!(index)));
            Ok(json!(block.map(|(_, kind, _, _)| kind)))
        })
        .map_err(|error| error.message.into())
}

fn block_fact(field: &Value, index: u64, tag: &str) -> Value {
    match field.as_str() {
        Some("type") => json!("block-end"),
        Some("index" | "block") => json!(index),
        Some("blockTypeFromPayload") => json!(tag),
        _ => Value::Null,
    }
}
