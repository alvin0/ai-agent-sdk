//! The same context, tool and embedding inputs can have different token estimates.
use ai_agent_sdk::{
    CONTEXT_WINDOW_EXCEEDED_CODE, Image, ImageDetail, Message, ToolSchema, estimate_context_tokens,
    estimate_embedding_tokens, estimate_message_tokens, estimate_text_block_tokens, estimate_text_tokens,
    is_context_window_exceeded_error, truncate_middle_to_tokens,
};
use serde_json::{Value, json};
use std::sync::Arc;

type Test = Result<(), Box<dyn std::error::Error>>;

fn expected() -> Result<Value, serde_json::Error> {
    serde_json::from_str(include_str!("estimates.json"))
}

#[test]
fn overflow_text_and_code_match_the_public_predicate() -> Test {
    let rows = expected()?;
    assert_eq!(rows.get("code"), Some(&json!(CONTEXT_WINDOW_EXCEEDED_CODE)));
    for row in rows.get("errors").and_then(Value::as_array).ok_or("cases")? {
        let text = row.get("detail").and_then(Value::as_str).ok_or("detail")?;
        assert_eq!(
            row.get("overflow"),
            Some(&json!(is_context_window_exceeded_error(text))),
            "{text}"
        );
    }
    Ok(())
}

fn budgets(text: &str, row: &Value) -> Test {
    assert_eq!(row.get("embedding"), Some(&json!(estimate_embedding_tokens(text))));
    assert_eq!(row.get("output"), Some(&json!(estimate_text_tokens(text))));
    for cut in row.get("cuts").and_then(Value::as_array).ok_or("cuts")? {
        let limit = u32::try_from(cut.get("limit").and_then(Value::as_u64).ok_or("limit")?)?;
        let result = truncate_middle_to_tokens(text, limit);
        assert_eq!(cut.get("text"), Some(&json!(result.text)));
        assert_eq!(cut.get("originalTokens"), Some(&json!(result.original_tokens)));
    }
    Ok(())
}

fn context(text: &str, row: &Value) -> Test {
    let mut message = Message::user_text("first", text);
    message
        .content
        .push(Image::base64("image/png", "YQ==").detail(ImageDetail::Low).into());
    message.content.extend(Message::user_text("second", "ok").content);
    assert_eq!(
        row.get("blocks"),
        Some(&json!(estimate_text_block_tokens(&message.content)))
    );
    assert_eq!(row.get("message"), Some(&json!(estimate_message_tokens(&message)?)));
    let message = Arc::new(message);
    let messages = [Arc::clone(&message), message];
    let tool = ToolSchema {
        name: "search".into(),
        description: "lookup 🌏".into(),
        parameters: json!({"type":"object"}),
        timeout: None,
    };
    let full = estimate_context_tokens(Some("an instruction"), &messages, &[tool])?;
    assert_eq!(row.get("full"), Some(&json!(full)));
    let plain = estimate_context_tokens(None, &messages, &[])?;
    assert_eq!(row.get("plain"), Some(&json!(plain)));
    Ok(())
}

#[test]
fn counts_and_middle_cuts_follow_the_same_units_as_the_reference() -> Test {
    for row in expected()?
        .get("measurements")
        .and_then(Value::as_array)
        .ok_or("rows")?
    {
        let text = row.get("text").and_then(Value::as_str).ok_or("text")?;
        budgets(text, row)?;
        context(text, row)?;
    }
    Ok(())
}
