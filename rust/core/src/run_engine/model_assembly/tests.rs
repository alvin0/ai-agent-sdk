use super::{Blocks, Fault, FinishMode};
use serde_json::{Value, json};

#[test]
fn finish_preserves_arrival_order_and_partial_text() -> Result<(), Fault> {
    let mut blocks = Blocks::default();
    blocks.text(5, ("text", "first "), None);
    blocks.text(1, ("text", "second"), None);
    blocks.text(5, ("text", "part"), None);
    let texts = blocks
        .finish(FinishMode::Complete, None)?
        .blocks
        .into_iter()
        .filter_map(|block| block.fields.get("text").and_then(Value::as_str).map(str::to_owned))
        .collect::<Vec<_>>();
    assert_eq!(texts, ["first part", "second"]);
    Ok(())
}

#[test]
fn truncation_prunes_replay_in_the_same_order() -> Result<(), Fault> {
    let mut blocks = Blocks::default();
    blocks.text(4, ("text", "kept"), None);
    blocks.tool(7, ("call", Some("lookup"), "{"));
    let replay = json!({"response":{"handle":5},"blocks":[{"handle":4},{"handle":7}]});
    let assembled = blocks.finish(FinishMode::Truncated, Some(replay))?;
    assert_eq!(assembled.blocks.len(), 1);
    assert_eq!(
        assembled.replay,
        Some(json!({"response":{"handle":5},"blocks":[{"handle":4}]}))
    );
    Ok(())
}

#[test]
fn interruption_ignores_whitespace_and_unexecuted_calls() -> Result<(), Fault> {
    let mut blocks = Blocks::default();
    blocks.text(0, ("text", "  "), None);
    blocks.text(1, ("reasoning", "retained"), None);
    blocks.tool(2, ("call", Some("lookup"), "{}"));
    let assembled = blocks.finish(FinishMode::Interrupted, None)?;
    assert_eq!(assembled.blocks.len(), 1);
    assert_eq!(
        assembled.blocks.first().map(|block| block.kind.as_str()),
        Some("reasoning")
    );
    Ok(())
}
