//! Block identities are safe integers and do not imply a dense sequence.
use ai_agent_sdk::{Agent, Chunk, Event, Finish, ModelRequest};
use futures_util::stream;
use serde_json::{Value, json};

#[tokio::test]
async fn wide_indexes_survive_assembly_and_publication() -> Result<(), Box<dyn std::error::Error>> {
    let data: Value = serde_json::from_str(include_str!("limit_decisions.json"))?;
    let wide = data.pointer("/malformed/wide").ok_or("wide index case")?;
    let index = 1_u64 << 32;
    let provider = move |_: ModelRequest| {
        stream::iter([
            Ok(Chunk::TextStart(index)),
            Ok(Chunk::Delta {
                index,
                text: "ok".into(),
            }),
            Ok(Chunk::TextEnd {
                index,
                text: "ok".into(),
            }),
            Ok(Chunk::usage(5, 2)),
            Ok(Chunk::Finish(Finish::Stop)),
        ])
    };
    let mut session = Agent::builder("a")
        .instructions("go")
        .model("p", "gpt-6-luna")
        .compaction(None)
        .build()?
        .session()
        .model_provider("p", provider)
        .open()?;
    let mut run = session.stream("go");
    let mut seen = Vec::new();
    while let Some(event) = run.next().await {
        if let Event::TextEnd { index, .. } | Event::TextDelta { index, .. } = event? {
            seen.push(index);
        }
    }
    let result = run.finish().await?;
    assert_eq!(Some(&json!(result.reason.kind())), wide.get("reason"));
    assert_eq!(seen, [index, index]);
    assert_eq!(result.text, "ok");
    Ok(())
}
