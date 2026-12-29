//! A consumer of the public crate, independent of SDK implementation and bindings.
use ai_agent_sdk::{Agent, AgentBuilder, Chunk, Error, Event, Finish, FunctionTool, ModelRequest, Role, tool};
use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    error,
    sync::Arc,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

type Test = Result<(), Box<dyn error::Error>>;
const QUESTION: &str = "Weather in Hue?";

fn helper() -> AgentBuilder {
    Agent::builder("helper").model("mock", "m-1").instructions("Be short.")
}

#[test]
fn create_and_validate() -> Test {
    assert!(matches!(Agent::builder("").build(), Err(Error::Config { .. })));
    assert!(matches!(helper().max_steps(0).build(), Err(Error::Config { .. })));
    let agent = helper().build()?;
    assert!(matches!(agent.session().open(), Err(Error::Config { .. })));
    let _session = agent.session().model_provider("mock", |_| stream::empty()).open()?;
    Ok(())
}

fn answer() -> Vec<Chunk> {
    vec![
        Chunk::text_start(0),
        Chunk::delta(0, "21 C"),
        Chunk::text_end(0, "21 C"),
        Chunk::usage(5, 2),
        Chunk::Finish(Finish::Stop),
    ]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn run_on_tokio() -> Test {
    let agent = helper().build()?;
    let mut session = agent
        .session()
        .model_provider("mock", |request: ModelRequest| {
            assert_eq!(request.provider, "mock");
            assert_eq!(request.model, "m-1");
            assert!(request.tools.is_empty());
            stream::iter(answer().into_iter().map(Ok))
        })
        .open()?;
    let reply = tokio::spawn(async move { session.run(QUESTION).await }).await??;
    assert_eq!(reply.text, "21 C");
    assert_eq!(reply.report.model_calls, 1);
    assert_eq!(reply.usage.total_tokens, 7);
    Ok(())
}

#[tokio::test]
async fn stream_is_pulled_and_can_be_abandoned() -> Test {
    let reads = Arc::new(AtomicUsize::default());
    let count = reads.clone();
    let mut session = helper()
        .build()?
        .session()
        .model_provider("mock", move |_| {
            let count = count.clone();
            stream::iter(answer().into_iter().map(Ok)).inspect(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
            })
        })
        .open()?;
    let mut events = session.stream(QUESTION);
    while let Some(event) = events.next().await {
        if let Event::TextDelta { text, .. } = event? {
            assert_eq!(text, "21 C");
            break;
        }
    }
    tokio::time::sleep(Duration::from_millis(15)).await;
    assert_eq!(reads.load(Ordering::SeqCst), 2);
    drop(events);
    assert_eq!(session.run("And tomorrow?").await?.text, "21 C");
    Ok(())
}

#[derive(Deserialize)]
struct WeatherArgs {
    city: String,
}

fn weather(executions: Arc<AtomicUsize>) -> FunctionTool {
    let schema = json!({"type":"object","properties":{"city":{"type":"string"}},"required":["city"]});
    tool("weather", "Weather of a city", schema, move |args: WeatherArgs, _| {
        executions.fetch_add(1, Ordering::SeqCst);
        async move {
            if args.city == "fail" {
                return Err(Error::tool("offline"));
            }
            Ok(json!({"city":args.city, "degrees":21}))
        }
    })
}

fn request_view(request: ModelRequest) -> Value {
    let messages: Vec<_> = request.messages.iter().map(|m| json!([m.role, m.content])).collect();
    json!({
        "provider":request.provider, "model":request.model, "system":request.system,
        "messages":messages, "tools":request.tools, "choice":request.tool_choice
    })
}

async fn compare_case(case: &str, args: Option<Value>) -> Test {
    // Only observations use JSON fixtures. All SDK inputs are typed.
    let fixture: Value = serde_json::from_slice(include_bytes!("parity.json"))?;
    let expected = fixture.get(case).ok_or("missing fixture")?;
    let (send, requests) = std::sync::mpsc::channel();
    let executions = Arc::new(AtomicUsize::default());
    let mut agent = helper();
    if args.is_some() {
        agent = agent.tool(weather(executions.clone()));
    }
    let mut session = agent
        .build()?
        .session()
        .model_provider("mock", move |request: ModelRequest| {
            let first = !request.messages.iter().any(|m| m.role() == Role::Assistant);
            let sent = send.send(request_view(request));
            assert!(sent.is_ok());
            let chunks = match &args {
                Some(a) if first => vec![
                    Chunk::tool_call(0, "w1", "weather", a.clone()),
                    Chunk::usage(5, 2),
                    Chunk::Finish(Finish::ToolCalls),
                ],
                _ => answer(),
            };
            stream::iter(chunks.into_iter().map(Ok))
        })
        .open()?;
    let mut events = session.stream(QUESTION);
    let mut names = Vec::new();
    while let Some(event) = events.next().await {
        names.push(event?.kind());
    }
    let reply = events.finish().await?;
    let actual = json!({
        "events": names, "requests":requests.try_iter().collect::<Vec<_>>(),
        "executions":executions.load(Ordering::SeqCst), "text":reply.text,
        "reason":reply.reason.kind(), "steps":reply.steps, "toolCalls":reply.tool_calls,
        "usage":reply.usage, "modelCalls":reply.report.model_calls,
    });
    assert_eq!(&actual, expected, "{case}");
    Ok(())
}

#[tokio::test]
async fn parity() -> Test {
    compare_case("answer", None).await?;
    compare_case("weather", Some(json!({"city":"Hue"}))).await?;
    compare_case("invalid", Some(json!({}))).await?;
    compare_case("failure", Some(json!({"city":"fail"}))).await
}
