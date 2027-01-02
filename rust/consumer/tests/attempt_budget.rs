//! Physical attempts that cannot be represented by a single set of logical counters.
use ai_agent_sdk::{
    Agent, AttemptDispatch, AttemptStatus, Chunk, Compaction, EndReason, Error, Finish, History, HistoryWrite, Limits,
    Model, ModelRequest, Response, Runtime, Team, Usage, run_agent, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
const MODEL: &str = "gpt-6-luna";

#[derive(Default)]
struct Calls {
    started: AtomicUsize,
    executed: AtomicUsize,
}

fn limits() -> Limits {
    Limits {
        total_tokens: Some(250),
        final_report_reserve_tokens: Some(0),
        ..Default::default()
    }
}

fn definition(calls: &Arc<Calls>, mode: &str) -> Result<Agent, Error> {
    let tally = calls.clone();
    let compact = (mode == "summary").then(|| Compaction {
        threshold_ratio: 0.022,
        retain_tokens: Some(50),
        compaction_retries: 0,
        ..Default::default()
    });
    Agent::builder("support")
        .model(if mode == "failover" { "pool" } else { "p" }, MODEL)
        .instructions("Look it up.")
        .context_window(32_000)
        .compaction(compact)
        .tool(tool("t", "t", json!({"type":"object"}), move |_: Value, _| {
            let count = tally.executed.fetch_add(1, Ordering::Relaxed);
            async move { Ok(count + 1) }
        }))
        .build()
}

fn reply(input: &ModelRequest, mode: &str, index: usize) -> Vec<Result<Chunk, Error>> {
    use AttemptDispatch::{NotSent, Sent, Unknown};
    if index > usize::from(mode == "failover") {
        return vec![
            Ok(Chunk::text_end(0, "done")),
            Ok(Chunk::usage(5, 2)),
            Ok(Chunk::Finish(Finish::Stop)),
        ];
    }
    if input.provider == "p" && mode != "total" {
        let mut first = Usage::default();
        first.input_tokens = Some(100);
        let dispatch = if mode == "not-sent" { NotSent } else { Sent };
        input.record_provider_attempt(AttemptStatus::Error, dispatch, first);
        if mode == "failover" {
            return vec![Err(Error::model("TRANSPORT", "offline"))];
        }
    }
    let mut total = Usage::default();
    total.total_tokens = Some(220);
    if mode == "open" {
        input.record_provider_attempt(AttemptStatus::Unknown, Unknown, Usage::default());
    } else {
        input.record_provider_attempt(AttemptStatus::Success, Sent, total);
    }
    if mode == "summary" {
        return vec![Ok(Chunk::text_end(0, "summary")), Ok(Chunk::Finish(Finish::Stop))];
    }
    let mut rows = Vec::new();
    if mode == "open" {
        rows.push(Ok(Chunk::UsageProgress(total)));
    }
    rows.push(Ok(Chunk::tool_call(0, "a", "t", json!({}))));
    rows.push(Ok(Chunk::Finish(Finish::ToolCalls)));
    rows
}

fn adapter(calls: &Arc<Calls>, mode: &str) -> impl Model + use<> {
    let progress = calls.clone();
    let selected = mode.to_owned();
    move |input: ModelRequest| {
        let started = progress.started.fetch_add(1, Ordering::Relaxed);
        stream::iter(reply(&input, &selected, started))
    }
}

fn history(mode: &str) -> Result<History, Error> {
    let mut journal = History::new(Default::default())?;
    let text = if mode == "summary" {
        "detail ".repeat(150)
    } else {
        "check".to_owned()
    };
    for id in 0..if mode == "summary" { 12 } else { 1 } {
        journal.append(HistoryWrite::user(format!("q{id}"), text.clone()))?;
    }
    Ok(journal)
}

fn terminal(answer: &Response, calls: &Calls) -> Value {
    let report = &answer.report;
    let reason = match answer.reason {
        EndReason::BudgetExhausted {
            budget,
            forced_final_answer,
        } => json!({
            "kind":answer.reason.kind(),"budget":budget.label(),"forcedFinalAnswer":forced_final_answer
        }),
        EndReason::UsageUnavailable => json!({"kind":answer.reason.kind(),
            "identified":report.attempts.first().is_some_and(|row|!row.model_call_id.is_empty())}),
        _ => json!({"kind":answer.reason.kind()}),
    };
    json!({"steps":answer.steps,"reason":reason,"calls":calls.started.load(Ordering::Relaxed),
        "executed":calls.executed.load(Ordering::Relaxed),"budget":report.budget_tokens})
}

async fn run(mode: &str) -> Test<Value> {
    let calls = Arc::new(Calls::default());
    let agent = definition(&calls, mode)?;
    let runtime = Runtime::builder()
        .model_provider("p", adapter(&calls, mode))
        .model_provider("backup", adapter(&calls, mode))
        .failover("pool", [("p", MODEL), ("backup", MODEL)])
        .build()?;
    let proposed = Arc::new(std::sync::OnceLock::new());
    let candidate = proposed.clone();
    let mut session = runtime
        .session(&agent)
        .on_turn_end(move |input| {
            candidate.get_or_init(|| input.model_call_id().map(str::to_owned));
            async { ai_agent_sdk::TurnEndDecision::End }
        })
        .limits(limits())
        .open_with_history(history(mode)?)?;
    let answer = session.run("check").await?;
    let mut result = terminal(&answer, &calls);
    let fields = result.as_object_mut().ok_or("terminal")?;
    let first = answer.report.attempts.first().ok_or("attempt")?;
    if matches!(answer.reason, EndReason::UsageUnavailable) {
        assert_eq!(answer.outcome().model_call_id(), Some(first.model_call_id.as_str()));
        assert_eq!(
            proposed.get().and_then(Option::as_deref),
            answer.outcome().model_call_id()
        );
    }
    let attempts = answer
        .report
        .attempts
        .iter()
        .take_while(|a| a.model_call_id == first.model_call_id)
        .map(|a| json!({"dispatchState":a.dispatch_state,"reported":a.usage}))
        .collect::<Vec<_>>();
    fields.insert("mode".into(), json!(mode));
    fields.insert("reported".into(), json!(answer.report.usage));
    fields.insert("attempts".into(), json!(attempts));
    runtime.close(Duration::from_secs(1)).await;
    Ok(result)
}

fn fixture() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("attempt_budget.json"))?)
}

#[tokio::test]
async fn count_only_dispatched_attempts_before_starting_a_tool() -> Test {
    let cases = fixture()?;
    let rows = cases.get("rows").and_then(Value::as_array).ok_or("cases")?;
    assert_eq!(rows.len(), 6);
    let mut actual = Vec::new();
    for row in rows {
        let mode = row.get("mode").and_then(Value::as_str).ok_or("case")?;
        actual.push(run(mode).await?);
    }
    assert_eq!(&actual, rows);
    Ok(())
}

#[tokio::test]
async fn direct_runs_and_team_bills_use_the_same_attempt_evidence() -> Test {
    let calls = Arc::new(Calls::default());
    let agent = definition(&calls, "sent")?;
    let session = || {
        agent
            .session()
            .limits(limits())
            .model_provider("p", adapter(&calls, "sent"))
    };
    let mut direct = run_agent(session(), history("sent")?)?;
    let answer = direct.stream().finish().await?;
    let expected = fixture()?;
    assert_eq!(Some(terminal(&answer, &calls)), expected.get("direct").cloned());
    calls.started.store(0, Ordering::Relaxed);
    calls.executed.store(0, Ordering::Relaxed);
    let team = Team::builder(session(), session()).open()?;
    team.run("check").await?;
    let snapshot = team.snapshot().await?;
    let member = snapshot.members.iter().find(|row| row.name == "lead").ok_or("lead")?;
    let usage = member.usage.as_ref().ok_or("usage")?;
    let actual = json!({"calls":calls.started.load(Ordering::Relaxed),"executed":calls.executed.load(Ordering::Relaxed),
        "budget":usage.budget_tokens()});
    team.close().await?;
    assert_eq!(Some(actual), expected.get("team").cloned());
    Ok(())
}
