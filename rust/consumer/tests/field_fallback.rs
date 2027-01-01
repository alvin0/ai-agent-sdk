//! Retry once without an optional field, retaining the primary metadata.
use ai_agent_sdk::{Chunk, Error, Model, ModelRequest, runtime::http::FieldFallbackAdapter};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Default)]
struct Trace(Arc<Mutex<Vec<String>>>);

impl Trace {
    fn note(&self, event: &str) {
        if let Ok(mut trace) = self.0.lock() {
            trace.push(event.to_owned());
        }
    }
}

struct Closing(Trace);
impl Drop for Closing {
    fn drop(&mut self) {
        self.0.note("closed");
    }
}

fn delta(text: &str) -> Chunk {
    Chunk::Delta {
        index: 0,
        text: text.to_owned(),
    }
}

fn model(trace: &Trace, recognize: bool) -> FieldFallbackAdapter {
    let active = trace.clone();
    let primary = move |_: ModelRequest| {
        active.note("primary");
        stream::iter([
            Ok(delta("started")),
            Err(Error::model("FIELD", "optional field rejected")),
        ])
    };
    let backup = trace.clone();
    let retry = move |_: ModelRequest| {
        backup.note("backup");
        let close = Closing(backup.clone());
        stream::unfold(close, |guard| async move { Some((Ok(delta("retry")), guard)) })
    };
    let check = trace.clone();
    FieldFallbackAdapter::new(primary, retry, move |error| {
        assert!(matches!(error,Error::Model{code,..} if code=="FIELD"));
        check.note("check");
        recognize
    })
}

async fn exercise(recognize: bool) -> Test<Value> {
    let trace = Trace::default();
    let adapter = model(&trace, recognize);
    let open = || adapter.stream(ModelRequest::new("fixture", "gpt-6-luna"));
    let mut lazy = open();
    let mut first = open();
    let mut second = open();
    trace.note("opened");
    for slot in [0, 1, 0, 1, 2] {
        let result = match slot {
            0 => first.next().await,
            1 => second.next().await,
            _ => lazy.next().await,
        };
        match result.ok_or("unexpected end")? {
            Ok(Chunk::Delta { text, .. }) => trace.note(&text),
            Err(Error::Model { code, .. }) if code == "FIELD" => trace.note("error"),
            _ => return Err("expected a text delta or original field error".into()),
        }
    }
    drop(first);
    drop(second);
    drop(lazy);
    assert_eq!(adapter.disabled(), recognize);
    let events = trace.0.lock().map_err(|_| "trace lock")?;
    Ok(json!(*events))
}

#[tokio::test]
async fn rejected_fields_retry_per_call_and_disable_per_adapter() -> Test {
    let expected: Value = serde_json::from_str(include_str!("field_fallback.json"))?;
    let actual = json!({"allowed":exercise(true).await?,"refused":exercise(false).await?});
    assert_eq!(actual, expected);
    Ok(())
}
