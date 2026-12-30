//! Compare complete model inputs and question handling against the reference binding.
use ai_agent_sdk::{
    Agent, AgentMode, Chunk, Commentary, Error, Finish, Limits, ModelRequest, UserInputDecision, UserInputRequest,
    UserInputResponse,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<Value>>>;

fn push(log: &Log, row: Value) -> usize {
    let Ok(mut rows) = log.lock() else { return 0 };
    rows.push(row);
    rows.len()
}

fn question(kind: &str) -> String {
    match kind {
        "invalid" => "{}".into(),
        "broken" => "{".into(),
        _ => concat!(
            r#"{"questions":[{"header":"Color","question":"Which?","id":"color","options":["#,
            r#"{"label":"Red","description":"Red option"},{"label":"Blue","description":"Blue option"}]}]}"#
        )
        .into(),
    }
}

fn respond(kind: &str, index: usize) -> Vec<Chunk> {
    let ask = kind != "deep";
    let tool = if ask && index == 1 {
        Some(Chunk::raw_call(0, "question", "request_user_input", question(kind)))
    } else if index == 1 + usize::from(ask) {
        Some(Chunk::raw_call(
            0,
            "submit",
            "submit_result",
            r#"{"summary":"done","evidence":["checked"]}"#,
        ))
    } else {
        None
    };
    if let Some(tool) = tool {
        vec![tool, Chunk::usage(5, 2), Chunk::Finish(Finish::ToolCalls)]
    } else {
        vec![
            Chunk::text_end(0, "done"),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ]
    }
}

fn model(kind: &str, input: ModelRequest, log: &Log) -> Vec<Chunk> {
    let tools = input.tools.iter().map(|tool| tool.name.as_str()).collect::<Vec<_>>();
    let messages = input
        .messages
        .iter()
        .map(|m| json!([m.role, m.content]))
        .collect::<Vec<_>>();
    let index = push(log, json!({"tools":tools,"system":input.system,"messages":messages}));
    respond(kind, index)
}

async fn decide(kind: &str, request: Arc<UserInputRequest>, log: Log) -> UserInputDecision {
    push(&log, json!(request.as_ref()));
    let Some(question) = request.questions.first() else {
        return UserInputDecision::Abort;
    };
    match kind {
        "timeout" => std::future::pending().await,
        "abort" => UserInputDecision::Abort,
        _ => {
            let value = if kind == "free" { "purple" } else { "Red" };
            UserInputResponse::default().answer(&question.id, value).into()
        }
    }
}

async fn run(kind: &'static str, log: Log, requests: Log) -> Result<String, Error> {
    let mode = match kind {
        "missing" | "interactive" => AgentMode::DeepHumanInLoop,
        "basic" => AgentMode::Basic,
        _ => AgentMode::Deep,
    };
    let mut options = Agent::builder("a")
        .instructions("x")
        .model("p", "test")
        .mode(mode)
        .commentary(match kind {
            "concise" => Commentary::Concise,
            "off" => Commentary::Off,
            _ => Commentary::Auto,
        })
        .limits(Limits {
            steps: Some(4),
            ..Limits::default()
        })
        .build()?
        .session()
        .model_provider("p", move |request: ModelRequest| {
            stream::iter(model(kind, request, &requests).into_iter().map(Ok))
        });
    if !matches!(kind, "deep" | "missing") {
        options = options.user_input(move |request| decide(kind, request, log.clone()));
    }
    if kind == "timeout" {
        options = options.user_input_timeout(Duration::from_millis(20));
    }
    Ok(options.open()?.run("hi").await?.text)
}

async fn scenario(kind: &'static str) -> Test<Value> {
    let requests = Log::default();
    let log = Log::default();
    let outcome = match run(kind, log.clone(), requests.clone()).await {
        Ok(text) => json!(text),
        Err(Error::Config { message }) => json!([null, message]),
        Err(error) => return Err(error.into()),
    };
    Ok(json!({"kind":kind,"log":*log.lock().map_err(|_|"log")?,
        "model":*requests.lock().map_err(|_|"model")?,"outcome":outcome}))
}

#[tokio::test]
async fn modes_share_question_admission_and_submission_with_the_binding() -> Test {
    let expected: Vec<Value> = serde_json::from_str(include_str!("deep_control.json"))?;
    for kind in [
        "basic",
        "deep",
        "missing",
        "ask",
        "interactive",
        "free",
        "invalid",
        "broken",
        "abort",
        "timeout",
        "concise",
        "off",
    ] {
        let row = expected
            .iter()
            .find(|v| v.get("kind") == Some(&json!(kind)))
            .ok_or("case")?;
        assert_eq!(&scenario(kind).await?, row, "{kind}");
    }
    Ok(())
}

fn prompt(id: &str) -> Arc<UserInputRequest> {
    use ai_agent_sdk::{UserInputQuestion, UserInputRequestId};
    Arc::new(UserInputRequest {
        request_id: UserInputRequestId::new(id),
        call_id: UserInputRequestId::new(id),
        step: 2,
        turn: 1,
        is_blocking: true,
        questions: vec![UserInputQuestion {
            id: "color".into(),
            header: "Color".into(),
            question: "Which?".into(),
            options: vec![],
            allow_free_form: true,
        }],
    })
}

#[tokio::test]
async fn interactive_broker_holds_invalid_replies_and_settles_once() -> Test {
    use ai_agent_sdk::InteractiveUserInputBroker;
    let broker = InteractiveUserInputBroker::with_max_pending(1)?;
    let opened = Log::default();
    let events = opened.clone();
    let sub = broker.on_request(move |item| {
        push(&events, json!(item.request_id.as_str()));
    });
    let pending = broker.request(prompt("first"))?;
    let duplicate = broker.request(prompt("first")).err().ok_or("duplicate")?.to_string();
    let full = broker.request(prompt("second")).err().ok_or("limit")?.to_string();
    let malformed = broker.resolve("first", UserInputResponse::default());
    let open = broker
        .pending()
        .iter()
        .map(|r| r.request_id.as_str().to_owned())
        .collect::<Vec<_>>();
    let answer = UserInputResponse::default().answer("color", "Blue");
    let sent = broker.resolve("first", answer.clone());
    let again = broker.resolve("first", answer);
    drop(sub);
    let last = broker.request(prompt("last"))?;
    broker.abort_all();
    let UserInputDecision::Answered(reply) = pending.await else {
        return Err("expected a response".into());
    };
    assert!(matches!(last.await, UserInputDecision::Abort));
    let opened = opened.lock().map_err(|_| "poisoned")?;
    let row = json!({"kind":"queue","opened":*opened,"duplicate":duplicate,"full":full,
        "malformed":malformed,"open":open,"sent":sent,"again":again,"reply":reply,"last":"abort"});
    let cases: Vec<Value> = serde_json::from_str(include_str!("deep_control.json"))?;
    assert_eq!(cases.last(), Some(&row));
    let waiting = broker.request(prompt("drop"))?;
    drop(waiting);
    assert!(broker.pending().is_empty());
    Ok(())
}
