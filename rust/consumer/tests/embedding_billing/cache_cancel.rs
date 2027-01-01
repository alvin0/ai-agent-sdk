//! Cancellation at the cache boundary, including a fully cached request.
use super::{Purpose, Recorder, Test, Value, json};
use ai_agent_sdk::embedding::{CallOptions, Cancel};

#[derive(serde::Deserialize)]
struct Case {
    at: u32,
    miss: bool,
    reads: usize,
    writes: usize,
    result: Value,
}

#[tokio::test]
async fn cached_requests_honor_cancellation_after_the_last_read() -> Test {
    let fixture = include_str!("../embedding_cache_cancel.json");
    for case in serde_json::from_str::<Vec<Case>>(fixture)? {
        let store = Recorder::default();
        let model = store.model("s")?;
        let purpose = Purpose::RetrievalQuery;
        model.embed_many(["a", "b"], purpose).await?;
        store.state().trace.clear();
        let cancel = Cancel::new();
        store.state().abort_read = Some((case.at, cancel.clone()));
        let options = CallOptions {
            cancel,
            ..Default::default()
        };
        let values = if case.miss { ["a", "c"] } else { ["a", "b"] };
        let result = match model.embed_with(values, purpose, options).await {
            Ok(_) => json!("ok"),
            Err(error) => json!([format!("EmbeddingError: {error}"), error.code()]),
        };
        let state = store.state();
        let count = |property: &str| state.trace.iter().filter(|entry| entry.get(property).is_some()).count();
        assert_eq!(count("get"), case.reads);
        assert_eq!(count("set"), case.writes);
        assert_eq!(result, case.result);
    }
    Ok(())
}
