//! A finish with adapter metadata is terminal on every invocation path.
use ai_agent_sdk::{
    Agent, Chunk, Compaction, EndReason, Error, Finish, History, HistoryWrite, ReplayState, SessionBuilder, Team,
    model_stream, team::Task,
};
use serde_json::{Value, json};
use std::time::Duration;

type Test = Result<(), Box<dyn std::error::Error>>;
const LIMIT: Duration = Duration::from_secs(3);

fn expected(key: &str) -> Result<Value, Box<dyn std::error::Error>> {
    let cases: Value = serde_json::from_str(include_str!("finishes.json"))?;
    Ok(cases.get(key).ok_or("fixture")?.clone())
}

fn builder(id: &str) -> Result<SessionBuilder, Error> {
    let agent = Agent::builder(id)
        .model("p", "gpt-6-luna")
        .instructions("Check")
        .compaction(Some(Compaction {
            auto: false,
            retain_tokens: Some(10),
            max_input_tokens: Some(500),
            ..Default::default()
        }))
        .build()?;
    Ok(agent.session().model_provider("p", |_| {
        let finish = Chunk::FinishWithReplay {
            reason: Finish::Stop,
            replay: ReplayState::new("fixture"),
        };
        assert_eq!(finish.kind(), "finish");
        model_stream([Chunk::text_end(0, "retained"), Chunk::usage(5, 2), finish])
    }))
}

fn journal() -> Result<History, Error> {
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("a", "remember this ".repeat(200)))?;
    history.append(HistoryWrite::user("b", "again ".repeat(120)))?;
    history.append(HistoryWrite::user("c", "keep me"))?;
    Ok(history)
}

#[tokio::test]
async fn direct_run_settles_normally() -> Test {
    let mut session = builder("agent")?.open()?;
    let answer = session.run("read").await?;
    assert_eq!(answer.reason, EndReason::Completed);
    assert_eq!(json!(answer.text), expected("direct")?);
    assert_eq!(answer.report.model_calls, 1);
    let message = session.history().last().ok_or("reply")?;
    let state = message.replay_state().ok_or("replay state")?;
    assert_eq!(state.protocol(), Some("fixture"));
    assert!(state.blocks().is_none());
    Ok(())
}

#[tokio::test]
async fn lead_and_worker_settle_normally() -> Test {
    let team = Team::builder(builder("lead")?, builder("worker")?).open()?;
    let member = team
        .spawn(Task {
            name: "member".into(),
            task: "read".into(),
            ..Default::default()
        })
        .await?;
    let work = tokio::time::timeout(LIMIT, member.result()).await??;
    let lead = tokio::time::timeout(LIMIT, team.run("reply")).await??;
    team.close().await?;
    assert_eq!(lead.reason, EndReason::Completed);
    assert_eq!(
        json!([work.reason == EndReason::Completed, work.text, lead.text]),
        expected("team")?
    );
    Ok(())
}

#[tokio::test]
async fn session_summary_commits() -> Test {
    let mut session = builder("agent")?.open_with_history(journal()?)?;
    let checkpoint = session.compact(LIMIT).await?.ok_or("expected summary")?;
    assert_eq!(json!(checkpoint.summary), expected("summary")?);
    assert_eq!(session.history_generation(), 1);
    Ok(())
}

#[tokio::test]
async fn standalone_summary_commits() -> Test {
    let mut journal = journal()?;
    let mut compactor = builder("agent")?.context_compactor()?;
    let checkpoint = compactor
        .compact_now(&mut journal, &[], LIMIT)
        .await?
        .ok_or("expected summary")?;
    assert_eq!(json!(checkpoint.summary), expected("standalone")?);
    assert_eq!(journal.generation(), 1);
    Ok(())
}
