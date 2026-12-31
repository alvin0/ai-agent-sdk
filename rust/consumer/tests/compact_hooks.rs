//! Compare manual and pressure-driven compaction with the same TypeScript session fixture.
use ai_agent_sdk::{
    Agent, Chunk, Compaction, Error, Finish, Hook, HookData, HookEvent, HookInput, HookOutput, ModelRequest,
    model_stream,
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn answer(kind: &str, calls: &Mutex<Vec<Value>>, input: HookInput) -> Result<HookOutput, Error> {
    let (name, trigger, summary) = match input.data() {
        HookData::PreCompact { trigger, .. } => ("PreCompact", trigger, None),
        HookData::PostCompact { trigger, summary, .. } => ("PostCompact", trigger, summary.as_deref()),
        _ => return Err(Error::host("unexpected hook")),
    };
    let identity = (input.conversation_id.is_some(), input.run_id.is_some());
    let row = json!([
        name,
        trigger.kind(),
        summary,
        identity.0,
        identity.1,
        input.turn,
        input.step
    ]);
    calls.lock().map_err(|_| Error::host("calls"))?.push(row);
    let reply = HookOutput::default();
    Ok(if name == kind {
        reply.stop("halt")
    } else if name == "PreCompact" && kind == "block" {
        reply.block("wait")
    } else if name == "PreCompact" {
        reply.custom_instructions("preserve the timeline")
    } else {
        reply
    })
}

async fn run(auto: bool, kind: &'static str) -> Test<Value> {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    let options = Compaction {
        auto,
        max_input_tokens: Some(1000),
        retain_tokens: Some(20),
        ..Default::default()
    };
    let mut builder = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("x")
        .memory(false)
        .compaction(Some(options))
        .build()?
        .session()
        .model_provider("p", move |request: ModelRequest| {
            let mut record = seen.lock().unwrap_or_else(|err| err.into_inner());
            let instructions =
                serde_json::to_string(&request.messages).is_ok_and(|text| text.contains("preserve the timeline"));
            record.push(instructions);
            let text = if record.len() == 2 { "short" } else { "ok" };
            model_stream([
                Chunk::text_end(0, text),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::Stop),
            ])
        });
    for event in [HookEvent::PreCompact, HookEvent::PostCompact] {
        let log = calls.clone();
        builder = builder.lifecycle_hook(Hook::new(event), move |input| {
            std::future::ready(answer(kind, &log, input))
        });
    }
    let mut session = builder.open()?;
    session
        .run("one two three four five six seven eight nine ten ".repeat(180))
        .await?;
    let result = if auto {
        session.run("two").await.map(|_| json!("success"))
    } else {
        session
            .compact(Duration::from_secs(3))
            .await
            .map(|result| json!(result.map(|r| r.summary)))
    };
    let status = match result {
        Ok(value) => value,
        Err(Error::Hook { code, message }) => json!([code, message]),
        Err(err) => return Err(err.into()),
    };
    Ok(
        json!({"auto":auto,"kind":kind,"calls":*calls.lock().map_err(|_|"calls")?,
        "requests":*requests.lock().map_err(|_|"requests")?,"status":status}),
    )
}

#[tokio::test]
async fn compaction_decisions_control_summary_requests_and_retained_results() -> Test {
    let expected: Vec<Value> = serde_json::from_str(include_str!("compact_hooks.json"))?;
    let mut cases = expected.iter();
    for auto in [true, false] {
        for kind in ["pass", "block", "PreCompact", "PostCompact"] {
            let actual = run(auto, kind).await?;
            assert_eq!(cases.next(), Some(&actual), "{auto}/{kind}");
        }
    }
    assert_eq!(cases.next(), None);
    Ok(())
}
