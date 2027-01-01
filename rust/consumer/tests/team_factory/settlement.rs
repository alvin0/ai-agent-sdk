use super::*;
#[tokio::test]
async fn factory_expiry_reaches_the_lead_as_a_tool_deadline() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("../team_settlement.json"))?;
    let expected = fixture
        .pointer("/deadline/1")
        .and_then(Value::as_str)
        .ok_or("timeout")?;
    let session = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .build()?
        .session()
        .model_provider("offline", move |request: ModelRequest| {
            if let Some(text) = replies(&request).first() {
                return model_stream([Chunk::text_end(0, text), Chunk::Finish(Finish::Stop)]);
            }
            let task = json!({"name":"alpha","task":"first"});
            model_stream([
                Chunk::tool_call(0, "spawn", "spawn_agent", task),
                Chunk::Finish(Finish::ToolCalls),
            ])
        });
    let team = Team::from_lead(session)
        .options(TeamOptions {
            progressive_tool_disclosure: Some(false),
            spawn_timeout_ms: Some(60),
            ..Default::default()
        })
        .worker_factory(|request| make(request, "timeout", Log::default(), Log::default()))
        .open()?;
    let reply = tokio::time::timeout(std::time::Duration::from_secs(3), team.run("hi")).await??;
    assert_eq!(format!("lead 2: = {}", reply.text), expected);
    let invalid = Task {
        name: "bad name".into(),
        task: " ".into(),
        ..Default::default()
    };
    let failure = team.spawn(invalid).await.err().ok_or("invalid spawn accepted")?;
    let Error::Tool { message, .. } = failure else {
        return Err(failure.into());
    };
    assert_eq!(fixture.pointer("/admission/message"), Some(&json!(message)));
    team.close().await?;
    Ok(())
}
