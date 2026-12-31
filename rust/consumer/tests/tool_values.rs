//! Public tool errors and the content delivered to the next model step.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, Limits, ModelRequest, TOOL_ERROR_CODES, ToolError, ToolErrorRendering,
    ToolOutputOverflowPolicy, render_tool_error, tool, tool_error_disposition, tool_failure,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
fn recorded() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("tool_values.json"))?)
}

fn options() -> [ToolErrorRendering; 5] {
    [
        ToolErrorRendering::default(),
        ToolErrorRendering::Legacy,
        ToolErrorRendering::custom(|error| Ok(format!("{} ({})", error.message, error.code))),
        ToolErrorRendering::custom(|_| Ok("   ".into())),
        ToolErrorRendering::custom(|_| Err(Error::host("fallback"))),
    ]
}

#[test]
fn standalone_failure_rendering_preserves_context_and_metadata() -> Test {
    let expected = recorded()?;
    let result = tool_failure("safe failure", "REMOTE_FAILURE")?
        .with_meta(serde_json::Map::from_iter([("note".into(), json!(1))]))
        .with_additional_context(ai_agent_sdk::ToolResult::text("Read this.")?.content().to_vec());
    assert_eq!(Some(json!(&result)), expected.get("failure").cloned());
    assert_eq!(result.meta().and_then(|meta| meta.get("note")), Some(&json!(1)));
    assert_eq!(result.additional_context().len(), 1);
    assert!(result.is_error());
    assert!(!result.concludes_turn());
    let rendered = options().map(|mode| render_tool_error(&result, &mode));
    assert_eq!(Some(json!(rendered)), expected.get("rendered").cloned());
    assert_eq!(Some(json!(TOOL_ERROR_CODES)), expected.get("codes").cloned());
    let errors: [Error; 3] = [
        ToolError::fatal("fatal").into(),
        ToolError::respond_to_model("recover").into(),
        Error::host("other"),
    ];
    let rows = errors
        .iter()
        .map(|e| {
            json!({"code":ToolError::of(e).map(|e|e.code),
        "disposition":tool_error_disposition(e)})
        })
        .collect::<Vec<_>>();
    assert_eq!(Some(json!(rows)), expected.get("choices").cloned());
    let custom = result.with_content(ai_agent_sdk::ToolResult::text("policy")?.content().to_vec());
    let preserved = render_tool_error(&custom, &ToolErrorRendering::custom(|_| Ok("bad".into())));
    assert_eq!(
        Some(json!(matches!(preserved, std::borrow::Cow::Borrowed(_)))),
        expected.get("retained").cloned()
    );
    Ok(())
}

async fn run(render: ToolErrorRendering, limit: Option<u32>) -> Test<Value> {
    let receipt = Arc::new(Mutex::new(None));
    let next = receipt.clone();
    let adapter = move |input: ModelRequest| {
        let result = input
            .messages
            .iter()
            .flat_map(|m| m.content.iter())
            .find(|block| block.kind == "tool-result");
        let rows = if let Some(block) = result {
            if let Ok(mut row) = next.lock() {
                *row = Some(block.clone())
            }
            vec![
                Chunk::text_end(0, "done"),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::Stop),
            ]
        } else {
            vec![
                Chunk::tool_call(0, "a", "t", json!({})),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::ToolCalls),
            ]
        };
        stream::iter(rows.into_iter().map(Ok))
    };
    let agent = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("call t")
        .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async {
            Err::<u32, Error>(
                ToolError::respond_to_model("safe failure")
                    .with_code("REMOTE_FAILURE")
                    .into(),
            )
        }))
        .build()?;
    let mut session = agent
        .session()
        .tool_error_rendering(render)
        .model_provider("p", adapter)
        .limits(Limits {
            tool_result_tokens: limit,
            tool_result_overflow: Some(ToolOutputOverflowPolicy::Truncate),
            ..Default::default()
        })
        .open()?;
    let response = session.run("check").await?;
    let block = receipt.lock().map_err(|_| "lock")?.take().ok_or("missing result")?;
    Ok(json!({"content":block.fields.get("content"),"error":block.fields.get("isError"),"text":response.text}))
}

#[tokio::test]
async fn render_before_applying_the_session_limit() -> Test {
    let mut rows = Vec::new();
    for mode in options() {
        rows.push(run(mode, None).await?)
    }
    let seen = Arc::new(Mutex::new(Vec::new()));
    let out = seen.clone();
    rows.push(
        run(
            ToolErrorRendering::custom(move |input| {
                if let Ok(mut fields) = out.lock() {
                    fields.extend([input.code.clone(), input.message.clone()])
                }
                Ok("read me ".repeat(600))
            }),
            Some(90),
        )
        .await?,
    );
    let expected = recorded()?;
    assert_eq!(Some(json!(rows)), expected.get("rows").cloned());
    assert_eq!(
        Some(json!(*seen.lock().map_err(|_| "lock")?)),
        expected.get("seen").cloned()
    );
    Ok(())
}

fn rounds(index: usize) -> Vec<Chunk> {
    if index == 0 {
        vec![
            Chunk::tool_call(0, "a", "t", json!({})),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::ToolCalls),
        ]
    } else {
        vec![
            Chunk::text_end(0, "ok"),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ]
    }
}

#[tokio::test]
async fn fatal_errors_end_the_turn_and_preserve_the_public_failure() -> Test {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let count = Arc::new(AtomicUsize::new(0));
    let calls = count.clone();
    let agent = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("call t")
        .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async {
            Err::<u32, Error>(ToolError::fatal("broken").with_code("BROKEN_CONTRACT").into())
        }))
        .build()?;
    let mut session = agent
        .session()
        .model_provider("p", move |_: ModelRequest| {
            stream::iter(rounds(calls.fetch_add(1, Ordering::Relaxed)).into_iter().map(Ok))
        })
        .open()?;
    let failure = session.run("check").await.err().ok_or("fatal error expected")?;
    let original = matches!(failure,Error::FatalTool{code,message}
        if code=="BROKEN_CONTRACT" && message=="broken");
    let actual = json!({"calls":count.load(Ordering::Relaxed),"original":original});
    assert_eq!(Some(actual), recorded()?.get("fatal").cloned());
    Ok(())
}

async fn spill(policy: ToolOutputOverflowPolicy) -> Test<Value> {
    use ai_agent_sdk::spill::{MemorySpillStore, SpillStore};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let count = AtomicUsize::new(0);
    let store = MemorySpillStore::new(Default::default())?;
    let result = Arc::new(Mutex::new(None));
    let copy = result.clone();
    let dump = tool("t", "t", json!({"type":"object"}), |_: Value, _| async {
        Ok("help ".repeat(100))
    })
    .max_output_tokens(50);
    let agent = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("call t")
        .tool(dump)
        .build()?;
    let mut session = agent
        .session()
        .spill_store(store.clone())
        .limits(Limits {
            tool_result_overflow: Some(policy),
            tool_result_tokens: Some(24),
            ..Default::default()
        })
        .model_provider("p", move |input: ModelRequest| {
            let observed = input
                .messages
                .iter()
                .flat_map(|row| row.content.iter())
                .find(|block| block.kind == "tool-result")
                .and_then(|block| block.fields.get("content"))
                .cloned();
            if let Ok(mut last) = copy.lock() {
                *last = observed;
            }
            stream::iter(rounds(count.fetch_add(1, Ordering::Relaxed)).into_iter().map(Ok))
        })
        .open()?;
    session.run("check").await?;
    let content = result.lock().map_err(|_| "lock")?.take().ok_or("expected content")?;
    let saved = store.read("spill:t:1", 0, 8).await?.is_some();
    Ok(json!({"content":content,"saved":saved}))
}

#[tokio::test]
async fn choosing_truncation_overrides_a_mounted_store() -> Test {
    use ToolOutputOverflowPolicy::{Auto, Spill, Truncate};
    let rows = [spill(Truncate).await?, spill(Spill).await?, spill(Auto).await?];
    assert_eq!(Some(json!(rows)), recorded()?.get("spills").cloned());
    Ok(())
}
