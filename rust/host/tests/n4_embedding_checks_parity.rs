use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, HostError, bridge::sync_policy::Fault},
        observability::companion::dispatch,
        testkit::{embedding_case, embedding_checks, run_embedding},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

#[tokio::test]
async fn replays_typescript_embedding_check_report() -> Result<(), Box<dyn std::error::Error>> {
    let recording: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/testkit/n4-embedding-checks.json"
    ))?;
    let retry_attempts = recording
        .get("retryAttempts")
        .and_then(Value::as_f64)
        .ok_or("missing retry count")?;
    let checks = Rc::new(RefCell::new(Vec::new()));
    let collected = Rc::clone(&checks);
    let host = TokioHost::new()?.with_callback("testkit.embeddingCheck", async move |alias, _| {
        let alias = alias
            .as_str()
            .ok_or_else(|| HostError::Other("missing check id".into()))?;
        let id = embedding_checks::check_id(alias);
        let result = recorded_case(alias, retry_attempts);
        let check = dispatch(
            "testkit.check",
            &json!({
                "id": id, "failed": result.is_err(), "detail": result.err().map(|error| error.message),
            }),
            &mut |_, _| Err(Fault::invalid("unexpected report effect")),
        )
        .map_err(|error| HostError::Other(error.to_string()))?;
        collected.borrow_mut().push(check);
        Ok(Value::Null)
    });
    run_embedding(&host, &AbortSignal::default()).await?;
    let checks = checks.take();
    let statuses: Vec<_> = checks.iter().map(|check| check.get("status")).collect();
    let mut report = dispatch("testkit.report", &json!(statuses), &mut |_, _| {
        Err(Fault::invalid("unexpected report effect"))
    })?;
    report
        .as_object_mut()
        .ok_or("invalid report")?
        .insert("checks".into(), json!(checks));
    assert_eq!(Some(&report), recording.get("report"));
    Ok(())
}

fn recorded_case(alias: &str, retry_attempts: f64) -> Result<(), Fault> {
    match alias {
        "mappingIndexFaithful" => embedding_checks::mapped_vector_count(0.0, 4.0),
        "abortStopsUnsent" => embedding_case::batch_limit(12.0, 12.0, "12", "12"),
        "retryNoResend" => embedding_checks::retry_count(retry_attempts, 9.0),
        "cacheKeyComposition" => embedding_checks::cache_miss("the dimensions", 4.0, 0.0),
        "spaceGuard" | "noModelFallback" => embedding_case::Check::Space.verify(false),
        "pluginGenerationOnly" => embedding_checks::plugin_kind("embedding-provider-plugin", false),
        _ => Ok(()),
    }
}
