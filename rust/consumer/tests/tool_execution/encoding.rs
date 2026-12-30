use super::{Cancel, Service, Test, ToolContext, ToolExecution, ToolResult, ToolReview, Value, json};

#[derive(serde::Deserialize)]
pub(super) struct Encoding {
    stored: String,
    supplied: String,
    result: String,
}

async fn invoke(store: &Service, text: &str, identity: bool) -> Test<String> {
    let field: Value = serde_json::from_str(text)?;
    let (identity, args) = if identity {
        (json!({"field":field}), json!({}))
    } else {
        (json!({}), json!({"field":field}))
    };
    let call = ToolReview {
        tool_name: "deliver".into(),
        args,
        context: ToolContext::new("one", 1, 2, Cancel::new()),
    };
    let result = ToolExecution::new(identity, |_| "saved".into())?
        .store(store.clone())
        .execute(call, std::future::ready(ToolResult::text(text.to_owned())))
        .await;
    match result {
        Ok(result) => Ok(result
            .value()
            .and_then(Value::as_str)
            .ok_or("missing stored value")?
            .to_owned()),
        Err(ai_agent_sdk::Error::Tool { code, .. }) => Ok(code),
        Err(e) => Err(e.into()),
    }
}

pub(super) async fn compare() -> Test {
    let pairs: Vec<Encoding> = serde_json::from_str(include_str!("../operation_encoding.json"))?;
    for pair in pairs {
        for identity in [false, true] {
            let store = Service::new("local");
            assert_eq!(invoke(&store, &pair.stored, identity).await?, pair.stored);
            assert_eq!(
                invoke(&store, &pair.supplied, identity).await?,
                pair.result,
                "{} vs {}, identity={identity}",
                pair.stored,
                pair.supplied
            );
        }
    }
    Ok(())
}
