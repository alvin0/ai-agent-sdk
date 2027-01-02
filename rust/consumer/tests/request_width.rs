//! The descriptor and UTF-8 projection share the published admission boundary.
use ai_agent_sdk::{Agent, Chunk, Finish, Limits, ModelRequest, Usage, model_stream, tool};
use serde::Deserialize;
use serde_json::{Value, json};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Case {
    kind: String,
    bytes: u32,
    calls: usize,
    codes: Vec<String>,
}

async fn verify(case: Case) -> Test {
    let mut builder = Agent::builder("a").model("p", "test").instructions("x");
    if case.kind == "tools" {
        builder = builder.tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async { Ok(1) }));
    }
    let mut session = builder
        .limits(Limits {
            model_request_bytes: Some(case.bytes),
            ..Default::default()
        })
        .build()?
        .session()
        .model_provider("p", |_: ModelRequest| {
            model_stream([
                Chunk::text_start(0),
                Chunk::delta(0, "ok"),
                Chunk::text_end(0, "ok"),
                Chunk::Usage(Usage::new(5, 2)),
                Chunk::Finish(Finish::Stop),
            ])
        })
        .open()?;
    let result = session.run("hé").await;
    let report = session.last_report().ok_or("missing report")?;
    assert_eq!(
        case.calls, report.model_calls,
        "{} {} {result:?}",
        case.kind, case.bytes
    );
    assert_eq!(case.codes, report.error_codes);
    Ok(())
}

#[tokio::test]
async fn limits_include_utf8_history_and_catalog_before_model_dispatch() -> Test {
    let cases: Vec<Case> = serde_json::from_str(include_str!("request_width.json"))?;
    assert_eq!(cases.len(), 4);
    for case in cases {
        verify(case).await?
    }
    Ok(())
}
