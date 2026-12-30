//! A consumer of the public crate, independent of SDK implementation and bindings.
mod common;
use ai_agent_sdk::{Agent, Chunk, Error, Event, Finish, FunctionTool, ModelRequest, Role, tool};
use common::{QUESTION, Test, answer, helper, request_view};
use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::Arc,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

#[test]
fn create_and_validate() -> Test {
    assert!(matches!(Agent::builder("").build(), Err(Error::Config { .. })));
    assert!(matches!(helper().max_steps(0).build(), Err(Error::Config { .. })));
    let agent = helper().build()?;
    assert!(matches!(agent.session().open(), Err(Error::Config { .. })));
    let _session = agent.session().model_provider("mock", |_| stream::empty()).open()?;
    Ok(())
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
    assert_eq!(reply.usage.total_tokens, Some(7));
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

#[tokio::test]
async fn callbacks_follow_the_shared_interceptor_and_broker_order() -> Test {
    for case in ["allow", "deny", "replace"] {
        callback_case(case).await?;
    }
    Ok(())
}

async fn callback_case(case: &'static str) -> Test {
    use ai_agent_sdk::{StepAction, ToolDecision};
    let (step, log) = std::sync::mpsc::channel::<String>();
    let (body, before, broker, batch) = (step.clone(), step.clone(), step.clone(), step.clone());
    let weather = tool(
        "weather",
        "Weather of a city",
        json!({"type":"object"}),
        move |args: WeatherArgs, _| {
            assert_eq!(args.city, if case == "replace" { "Hanoi" } else { "Hue" });
            assert!(body.send("execute".into()).is_ok());
            async { Ok("21 C") }
        },
    );
    let mut session = helper()
        .tool(weather)
        .build()?
        .session()
        .model_provider("mock", |request: ModelRequest| {
            let chunks = if request.messages.iter().any(|m| m.role() == Role::Assistant) {
                answer()
            } else {
                vec![
                    Chunk::tool_call(0, "w1", "weather", json!({"city":"Hue"})),
                    Chunk::Finish(Finish::ToolCalls),
                ]
            };
            stream::iter(chunks.into_iter().map(Ok))
        })
        .before_step(move |_| {
            assert!(step.send("beforeStep".into()).is_ok());
            async { StepAction::Proceed }
        })
        .before_tool(move |call| {
            assert!(before.send(format!("before {}", call.tool_name)).is_ok());
            async move {
                if case == "replace" {
                    ToolDecision::Replace(json!({"city":"Hanoi"}))
                } else {
                    ToolDecision::Ask("location".into())
                }
            }
        })
        .approve(move |request| callback_approval(request, broker.clone(), case))
        .after_tool_batch(move |calls| {
            assert_eq!(calls.len(), 1);
            assert!(batch.send("afterToolBatch".into()).is_ok());
            async {}
        })
        .open()?;
    let reply = session.run(QUESTION).await?;
    let fixture: Value = serde_json::from_slice(include_bytes!("parity.json"))?;
    let actual = json!({
        "log":log.try_iter().collect::<Vec<_>>(), "text":reply.text, "steps":reply.steps, "toolCalls":reply.tool_calls,
    });
    assert_eq!(&actual, fixture.get(case).ok_or("missing case")?);
    Ok(())
}

async fn callback_approval(
    request: ai_agent_sdk::Approval,
    broker: std::sync::mpsc::Sender<String>,
    case: &str,
) -> ai_agent_sdk::ApprovalAnswer {
    use ai_agent_sdk::ApprovalAnswer;
    assert_eq!(request.call.args, json!({"city":"Hue"}));
    let reason = request.reason.unwrap_or_default();
    assert!(
        broker
            .send(format!("request {} {reason}", request.call.tool_name))
            .is_ok()
    );
    tokio::task::yield_now().await;
    if case == "allow" {
        ApprovalAnswer::Allow
    } else {
        ApprovalAnswer::Deny(reason)
    }
}

type Log = std::sync::mpsc::Sender<&'static str>;

fn guarded_session(log: Log, invalid: bool) -> Result<ai_agent_sdk::SessionBuilder, Error> {
    let body = log.clone();
    let schema = json!({"type":"object","properties":{"city":{"type":"string"}},"required":["city"]});
    let weather = tool("weather", "Weather of a city", schema, move |_: WeatherArgs, _| {
        assert!(body.send("execute").is_ok());
        async { Ok("21 C") }
    });
    Ok(helper()
        .tool(weather)
        .build()?
        .session()
        .model_provider("mock", |request: ModelRequest| {
            let chunks = if request.messages.iter().any(|m| m.role() == Role::Assistant) {
                answer()
            } else {
                vec![
                    Chunk::tool_call(0, "w1", "weather", json!({"city":"Hue"})),
                    Chunk::Finish(Finish::ToolCalls),
                ]
            };
            stream::iter(chunks.into_iter().map(Ok))
        })
        .before_tool(move |_| {
            assert!(log.send("before").is_ok());
            async move {
                if invalid {
                    ai_agent_sdk::ToolDecision::Replace(json!({}))
                } else {
                    ai_agent_sdk::ToolDecision::Ask("location".into())
                }
            }
        }))
}

#[tokio::test]
async fn missing_approver_and_invalid_rewrite_never_execute_the_body() -> Test {
    let fixture: Value = serde_json::from_slice(include_bytes!("parity.json"))?;
    for case in ["noApprover", "invalidRewrite"] {
        let (send, log) = std::sync::mpsc::channel();
        let mut session = guarded_session(send, case == "invalidRewrite")?.open()?;
        let reply = session.run(QUESTION).await?;
        let actual = json!({"log":log.try_iter().collect::<Vec<_>>(),"text":reply.text,
            "steps":reply.steps,"toolCalls":reply.tool_calls});
        assert_eq!(&actual, fixture.get(case).ok_or("missing refusal")?);
    }
    Ok(())
}

struct OpenApproval(Log, ai_agent_sdk::Cancel);

impl Drop for OpenApproval {
    fn drop(&mut self) {
        let event = if self.1.reason().is_some() {
            "cancel"
        } else {
            "dropped without cancel"
        };
        let _ = self.0.send(event);
    }
}

#[tokio::test(start_paused = true)]
async fn dropping_or_stopping_a_session_cancels_the_broker_future() -> Test {
    let fixture: Value = serde_json::from_slice(include_bytes!("parity.json"))?;
    for explicit in [false, true] {
        check_broker_cancellation(explicit, &fixture).await?;
    }
    Ok(())
}

async fn check_broker_cancellation(explicit: bool, fixture: &Value) -> Test {
    let (send, log) = std::sync::mpsc::channel();
    let mut session = guarded_session(send.clone(), false)?
        .approve(move |request| {
            let log = send.clone();
            async move {
                let _active = OpenApproval(log.clone(), request.call.context.cancel);
                assert!(log.send("request").is_ok());
                std::future::pending().await
            }
        })
        .open()?;
    let signal = ai_agent_sdk::Cancel::new();
    let mut run = session.stream(QUESTION).with_cancel(signal.clone());
    while let Ok(Some(event)) = tokio::time::timeout(Duration::from_secs(1), run.next()).await {
        assert!(!matches!(event?, Event::AgentEnd));
    }
    if explicit {
        signal.cancel("stop");
        assert!(matches!(run.finish().await,Err(Error::Cancelled{reason}) if reason=="stop"));
    } else {
        drop(run);
    }
    let report = session.last_report().ok_or("missing terminal accounting")?;
    assert_eq!((report.model_calls, report.tool_calls), (1, 0));
    drop(session);
    let actual = json!({"log":log.try_iter().collect::<Vec<_>>(),"interrupted":true});
    assert_eq!(&actual, fixture.get("cancelApproval").ok_or("missing cancellation")?);
    Ok(())
}
