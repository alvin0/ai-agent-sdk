//! Raw argument bytes survive until the codec or the engine has decided to reject a call.
mod provider_peer;
use ai_agent_sdk::{
    Agent, Error, ToolDecision,
    runtime::http::{HttpModel, ModelProtocol},
    tool,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::TcpListener, time::timeout};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<Value>>>;

#[derive(Deserialize)]
struct Case {
    chat: bool,
    args: String,
    data: Vec<String>,
    text: Value,
    log: Vec<Value>,
    messages: Vec<Vec<Value>>,
}

fn record(log: &Log, value: Value) {
    if let Ok(mut rows) = log.lock() {
        rows.push(value);
    }
}

fn trace(chat: bool, body: &Value) -> Test<Vec<Value>> {
    let field = if chat { "messages" } else { "input" };
    let rows = body
        .get(field)
        .and_then(Value::as_array)
        .ok_or("missing model messages")?;
    Ok(rows
        .iter()
        .filter(|row| {
            if chat {
                matches!(row.get("role").and_then(Value::as_str), Some("assistant" | "tool"))
            } else {
                row.get("type")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.starts_with("function_call"))
            }
        })
        .cloned()
        .collect())
}

fn hooks(model: HttpModel, log: &Log) -> Result<ai_agent_sdk::Session, Error> {
    let body = log.clone();
    let review = log.clone();
    let batches = log.clone();
    let tool = tool("t", "test", json!({"type":"object"}), move |input: Value, _| {
        record(&body, json!(["execute", input]));
        std::future::ready(Ok(7))
    });
    Agent::builder("a")
        .instructions("x")
        .model("openai", "gpt-6-luna")
        .tool(tool)
        .build()?
        .session()
        .model_provider("openai", model)
        .memory(false)
        .before_tool(move |input| {
            record(&review, json!(["review", input.args]));
            std::future::ready(ToolDecision::Allow)
        })
        .after_tool_batch(move |calls| {
            let calls = calls
                .iter()
                .map(|r| json!([r.call_id, r.tool_name, r.is_error]))
                .collect::<Vec<_>>();
            record(&batches, json!(["batch", calls]));
            std::future::ready(())
        })
        .open()
}

async fn check(row: Case) -> Test {
    let peer = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/model", peer.local_addr()?);
    let protocol = if row.chat {
        ModelProtocol::ChatCompletions
    } else {
        ModelProtocol::Responses
    };
    let model = HttpModel::for_protocol(protocol, &url, || async { Ok("fixture".into()) })?;
    let log = Log::default();
    let mut session = hooks(model, &log)?;
    let mut requests = Vec::new();
    let run = session.run("hi");
    tokio::pin!(run);
    let result = loop {
        tokio::select! {
            response=&mut run=>break response,
            socket=peer.accept()=>{
                let (mut stream,_)=socket?;
                let message=provider_peer::request(&mut stream).await?;
                assert_eq!(message.path, "/model");
                let media_type = message.headers.get("content-type").map(String::as_str);
                assert_eq!(media_type, Some("application/json"));
                let reply=row.data.get(requests.len()).ok_or("unexpected third request")?;
                requests.push(trace(row.chat,&message.body)?);
                provider_peer::reply(stream,200,reply).await?;
            }
        }
    };
    check_result(result.map(|response| response.text), &row)?;
    assert_eq!(*log.lock().map_err(|_| "log")?, row.log, "{}", row.args);
    assert_eq!(requests, row.messages, "{}", row.args);
    Ok(())
}

fn check_result(result: Result<String, Error>, row: &Case) -> Test {
    match result {
        Ok(text) => assert_eq!(json!(text), row.text, "{}", row.args),
        Err(Error::Model { code, .. }) => {
            assert_eq!(Some(&json!(code)), row.text.get("code"), "{}", row.args)
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

#[tokio::test]
async fn streamed_arguments_reach_the_same_hooks_and_follow_up_request() -> Test {
    let cases: Vec<Case> = serde_json::from_str(include_str!("streamed_arguments.json"))?;
    assert_eq!(cases.len(), 6);
    for row in cases {
        timeout(Duration::from_secs(5), check(row)).await??;
    }
    Ok(())
}
