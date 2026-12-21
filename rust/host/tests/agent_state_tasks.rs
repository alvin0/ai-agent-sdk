use ai_agent_sdk::{
    TokioHost,
    core::{io::AbortSignal, memory::summarizer, skill::resources},
};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::VecDeque, error::Error, future::ready, rc::Rc};

type TestResult = Result<(), Box<dyn Error>>;

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_skill_resource_tools() -> TestResult {
    let recording: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/skill/resources.json"))?;
    let resources = recording.get("resources").ok_or("resources")?.clone();
    let paths = resources
        .as_object()
        .ok_or("resource object")?
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    let host = TokioHost::new()?
        .with_callback("skill.resourceState", |_, _| async {
            Ok(json!({"invocable": true, "activated": true}))
        })
        .with_callback("skill.resourcePaths", move |_, _| {
            let paths = json!(paths);
            async move { Ok(paths) }
        })
        .with_callback("skill.readResource", move |path: Value, _| {
            let content = path
                .as_str()
                .and_then(|path| resources.get(path))
                .cloned()
                .unwrap_or(Value::Null);
            async move { Ok(content) }
        });
    for case in recording.get("cases").and_then(Value::as_array).ok_or("cases")? {
        let input = serde_json::from_value(case.get("input").ok_or("input")?.clone())?;
        compare(case, resources::run(&host, input, &AbortSignal::default()).await)?;
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_compaction_summarizer() -> TestResult {
    let rows: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/memory/summarizer.json"))?;
    for case in rows {
        let chunks = case.get("chunks").and_then(Value::as_array).ok_or("chunks")?;
        let budget = case
            .get("prepared")
            .and_then(|config| config.get("maxTokens"))
            .and_then(Value::as_f64);
        let host = summary_host(chunks, budget)?;
        let limits = serde_json::from_value(json!({
            "maxSummaryTokens": 100, "maxSummaryRequestBytes": 1000,
            "maxSummaryStreamEvents": 5, "maxSummaryResponseBytes": 1000, "teardownTimeoutMs": 500,
        }))?;
        let result = summarizer::run(&host, limits, &AbortSignal::default()).await;
        compare(
            &case,
            result.map(|summary| json!({ "summary": summary, "provider": "fixture", "model": "summary" })),
        )?;
    }
    Ok(())
}

fn summary_host(chunks: &[Value], budget: Option<f64>) -> Result<TokioHost, Box<dyn Error>> {
    let queue = Rc::new(RefCell::new(VecDeque::from(chunks.to_vec())));
    let last = Rc::new(RefCell::new(Value::Null));
    let text = Rc::new(RefCell::new(Vec::new()));
    let finish = Rc::new(RefCell::new(Value::Null));
    let next = last.clone();
    let current = last.clone();
    let kept = text.clone();
    let terminal = finish.clone();
    Ok(TokioHost::new()?
        .with_callback("summary.usageStop", |_, _| async { Ok(Value::Null) })
        .with_callback("summary.resolveModel", |_, _| async {
            Ok(json!({ "maxOutputTokens": 80, "contextWindow": 71 }))
        })
        .with_callback("summary.prepareRequest", move |tokens: Value, _| {
            assert_eq!(tokens.as_f64(), budget);
            ready(Ok(json!(100)))
        })
        .with_callback("summary.open", |_, _| async { Ok(Value::Null) })
        .with_callback("summary.next", move |_, _| {
            let bytes = queue.borrow_mut().pop_front().map_or(Value::Null, |chunk| {
                let bytes = json!(chunk.to_string().len());
                *next.borrow_mut() = chunk;
                bytes
            });
            ready(Ok(bytes))
        })
        .with_callback("summary.push", move |_, _| {
            let current = current.borrow();
            let done = current.get("type").and_then(Value::as_str) == Some("finish");
            if done {
                *terminal.borrow_mut() = current.get("reason").cloned().unwrap_or_default();
            } else if let Some(block) = current.get("block").and_then(|block| block.get("text")) {
                kept.borrow_mut().push(block.clone());
            }
            ready(Ok(json!(done)))
        })
        .with_callback("summary.close", |_, _| async { Ok(Value::Null) })
        .with_callback("summary.account", |_, _| async { Ok(Value::Null) })
        .with_callback("summary.result", move |_, _| {
            let result = json!({ "kind": finish.borrow().get("kind"), "text": *text.borrow() });
            ready(Ok(result))
        }))
}

fn compare(case: &Value, result: Result<Value, Value>) -> TestResult {
    if let Some(error) = case.get("error") {
        assert_eq!(result.as_ref().err(), Some(error));
    } else {
        assert_eq!(
            result.map_err(|error| error.to_string())?,
            *case.get("output").ok_or("output")?
        );
    }
    Ok(())
}
