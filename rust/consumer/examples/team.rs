//! Run with cargo run --example team in rust/consumer. No credentials or network required.
//! A small scripted model asks both workers to count words and reads their answers.
use ai_agent_sdk::{Agent, Chunk, Content, Error, Finish, ModelRequest, Role, Team, model_stream, tool};
use futures_util::Stream;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Passage {
    text: String,
}

fn call(name: &str, input: Value) -> (Chunk, Finish) {
    let id = input.get("name").and_then(Value::as_str).unwrap_or(name).to_owned();
    (Chunk::tool_call(0, id, name, input), Finish::ToolCalls)
}

fn answer(text: impl Into<String>) -> (Chunk, Finish) {
    (Chunk::text_end(0, text), Finish::Stop)
}

fn results(request: &ModelRequest) -> String {
    let mut messages = Vec::new();
    for block in request.messages.iter().flat_map(|message| message.blocks()) {
        if let Content::ToolResult { blocks, .. } = block {
            messages.extend(
                blocks
                    .into_iter()
                    .filter_map(|item| item.fields.get("text")?.as_str().map(str::to_owned)),
            );
        }
    }
    messages.join("\n")
}

fn lead(request: &ModelRequest) -> (Chunk, Finish) {
    let turns = request
        .messages
        .iter()
        .filter(|message| message.role() == Role::Assistant)
        .count();
    match turns {
        0 => call(
            "spawn_agent",
            json!({"name":"alpha","task":"Count words in 'red sky'","context":"fresh"}),
        ),
        1 => call(
            "spawn_agent",
            json!({"name":"beta","task":"Count words in 'the blue sea'","context":"fresh"}),
        ),
        2 => call("wait_agents", json!({"targets":["alpha","beta"]})),
        _ => {
            let replies = results(request);
            assert!(replies.contains("2 words") && replies.contains("3 words"));
            answer("5 words across both passages")
        }
    }
}

fn worker(request: &ModelRequest) -> (Chunk, Finish) {
    let counts = results(request);
    if !counts.is_empty() {
        return answer(counts);
    }
    let first = request
        .messages
        .iter()
        .flat_map(|message| message.blocks())
        .any(|block| matches!(block,Content::Text(text) if text.contains("red sky")));
    let text = if first { "red sky" } else { "the blue sea" };
    call("count_words", json!({"text":text}))
}

fn model(request: ModelRequest) -> impl Stream<Item = Result<Chunk, Error>> + Send + 'static {
    let (chunk, finish) = if request.system.contains("Combine both counts.") {
        lead(&request)
    } else {
        worker(&request)
    };
    model_stream([chunk, Chunk::usage(5, 2), Chunk::Finish(finish)])
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Error> {
    let schema = json!({"type":"object","properties":{"text":{"type":"string"}},"required":["text"]});
    let count = tool(
        "count_words",
        "Count words in a passage",
        schema,
        |passage: Passage, _| async move { Ok(format!("{} words", passage.text.split_whitespace().count())) },
    );
    let lead = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .instructions("Combine both counts.")
        .build()?;
    let worker = Agent::builder("reader")
        .model("offline", "gpt-6-luna")
        .instructions("Count words using the tool.")
        .tool(count)
        .build()?;
    let team = Team::builder(
        lead.session().model_provider("offline", model),
        worker.session().model_provider("offline", model),
    )
    .open()?;
    let response = team.run("Count the words in 'red sky' and 'the blue sea'.").await;
    team.close().await?;
    println!("{}", response?.text);
    for member in team.usage().await {
        println!("{} used {:?} tokens", member.name, member.usage.total_tokens);
    }
    let bill = team.total_usage().await;
    println!(
        "Team tokens {:?}, complete {}",
        bill.usage.total_tokens, bill.authoritative
    );
    Ok(())
}
