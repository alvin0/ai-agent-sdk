//! Runtime definitions validate all capability namespaces and retain a reusable binding.
use ai_agent_sdk::{
    Agent, AgentBuilder, Chunk, Error, Finish, FunctionTool, Hook, HookEvent, HookOutput, ModelRequest, Runtime,
    RuntimeAgentError, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
fn tool_named(name: &str) -> FunctionTool {
    tool(name.to_owned(), "Tool", json!({"type":"object"}), |_: Value, _| async {
        Ok(json!(1))
    })
}

fn base() -> AgentBuilder {
    Agent::builder("desk").instructions("Answer.").model("p", "gpt-6-luna")
}

fn conflict(runtime: &Runtime, input: AgentBuilder) -> Test<Value> {
    let Err(RuntimeAgentError::Conflict(c)) = runtime.agent(input) else {
        return Err("expected conflict".into());
    };
    Ok(
        json!({"code": c.code(),"message":c.to_string(),"conflict":{"namespace":c.namespace(),
        "key":c.key(),"firstIndex":c.first_index(),"secondIndex":c.second_index()}}),
    )
}

async fn record(log: Arc<Mutex<Vec<&'static str>>>, label: &'static str) -> Result<HookOutput, Error> {
    log.lock().map_err(|_| Error::host("log"))?.push(label);
    Ok(HookOutput::default())
}

fn offline(counter: Arc<AtomicUsize>) -> Test<Runtime> {
    let runtime = Runtime::builder()
        .model_provider("p", move |_: ModelRequest| {
            let text = if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                "first"
            } else {
                "second"
            };
            stream::iter([
                Ok(Chunk::text_start(0)),
                Ok(Chunk::delta(0, text)),
                Ok(Chunk::text_end(0, text)),
                Ok(Chunk::usage(1, 2)),
                Ok(Chunk::Finish(Finish::Stop)),
            ])
        })
        .default_model("p", "gpt-6-luna")
        .build()?;
    Ok(runtime)
}

#[tokio::test]
async fn runtime_creation_checks_executable_names_in_order() -> Test {
    let calls = Arc::new(AtomicUsize::new(0));
    let runtime = offline(calls.clone())?;
    let duplicate = conflict(&runtime, base().tools(["t", "pen", "t"].map(tool_named)))?;
    let reserved = || base().tool(tool_named("load_skill"));
    let taken = conflict(&runtime, reserved().skill_ids(["draw"]))?;
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut definition = reserved().skill_ids(Vec::<String>::new());
    for (event, label) in [(HookEvent::SessionStart, "start"), (HookEvent::SessionEnd, "end")] {
        let captures = log.clone();
        definition = definition.lifecycle_hook(Hook::new(event), move |_| record(captures.clone(), label));
    }
    let agent = runtime.agent(definition)?;
    let defaults = [
        runtime.agent(Agent::builder("auto").instructions("Answer."))?.model(),
        runtime.agent(base().provider("p"))?.model(),
    ];
    let first = agent.generate("hi").await?;
    let mut run = agent.stream("hi")?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let mut ends = 0;
    while let Some(event) = run.next().await {
        if matches!(event?, ai_agent_sdk::Event::AgentEnd) {
            ends += 1
        }
    }
    assert_eq!(ends, 1);
    let second = run.finish().await?;
    let model = agent.model();
    let observed = log.lock().map_err(|_| "log")?.clone();
    let result = json!({"defaults":defaults,"calls":observed,"duplicate":duplicate,"taken":taken,"model":model,
        "answers":[first.text,second.text],"reason":second.reason.kind()});
    let original = agent.create_session()?;
    assert_eq!(original.lifecycle_hooks().count(), 2);
    let restored = agent.resume_session(original.snapshot()?)?;
    assert_eq!(original.conversation_id(), restored.conversation_id());
    let (a, b) = tokio::join!(agent.generate("a"), agent.generate("b"));
    assert_ne!(a?.outcome().trace_id(), b?.outcome().trace_id());
    runtime.close(Duration::from_secs(1)).await;
    assert!(agent.generate("withdrawn").await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    assert_eq!(
        result,
        serde_json::from_str::<Value>(include_str!("runtime_admission.json"))?
    );
    Ok(())
}

#[tokio::test]
async fn explicit_selection_and_runtime_preference_disambiguate_two_routes() -> Test {
    let builder = || {
        Runtime::builder()
            .model_provider("p", |_: ModelRequest| stream::pending::<Result<Chunk, Error>>())
            .model_provider("q", |_: ModelRequest| stream::pending::<Result<Chunk, Error>>())
            .default_model("p", "gpt-6-luna")
            .default_model("q", "gpt-6-luna")
    };
    let input = || Agent::builder("desk").instructions("Answer.");
    let runtime = builder().build()?;
    assert!(runtime.agent(input()).is_err());
    assert!(runtime.agent(input().provider("missing")).is_err());
    assert!(runtime.agent(input().model("q", "")).is_err());
    assert_eq!(runtime.agent(base())?.model().provider, "p");
    runtime.close(Duration::from_secs(1)).await;
    let selected = builder().default_provider("q").build()?;
    assert_eq!(selected.agent(input())?.model().provider, "q");
    assert_eq!(selected.agent(input().provider("p"))?.model().provider, "p");
    selected.close(Duration::from_secs(1)).await;
    Ok(())
}
