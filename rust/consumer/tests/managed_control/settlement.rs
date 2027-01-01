use super::*;
use ai_agent_sdk::{
    Error,
    team::{AgentTeam, AgentTeamEvent, DefinedAgentTeamMember, TeamTimelineData, WaitReservation},
};
fn external_bill(run: &str) -> ai_agent_sdk::team::TeamSettlementUsage {
    use ai_agent_sdk::{
        Usage,
        team::{RunUsageReport, TeamSettlementUsage, UsageCoverage},
    };
    let mut reported = Usage::new(5, 2);
    reported.total_tokens = Some(9);
    reported.cache_read_tokens = Some(3);
    reported.cache_write_tokens = Some(1);
    reported.reasoning_tokens = Some(2);
    let coverage = UsageCoverage {
        logical_calls: 2,
        attempts: 3,
        complete: 1,
        partial: 1,
        estimated: 1,
        possibly_billed_attempts_without_usage: 1,
        ..Default::default()
    };
    let mut estimate = Usage::new(4, 3);
    estimate.total_tokens = Some(7);
    let report = RunUsageReport::new(reported, coverage, false)
        .with_estimate(estimate)
        .with_budget_tokens(12);
    TeamSettlementUsage::new(run, report)
}

#[tokio::test]
async fn external_worker_bills_are_attached_once_per_run_without_double_charging() -> Test {
    use ai_agent_sdk::team::TeamTimelineData;
    let team = Team::builder(idle("lead")?, idle("worker")?)
        .options(TeamOptions {
            auto_lead_coordination: Some(false),
            ..Default::default()
        })
        .open()?;
    team.spawn(Task {
        name: "reader".into(),
        task: "Review.".into(),
        ..Default::default()
    })
    .await?;
    team.when_quiet().await?;
    let before = team.total_usage().await;
    let mut timeline = team.subscribe().await?;
    let expired = AgentMemberOutcome::failed("late").with_status(TeamSettlementStatus::Timeout);
    let success = AgentMemberOutcome::completed("found it");
    for (id, result) in [
        ("external-a", expired),
        ("external-a", success.clone()),
        ("external-b", success),
    ] {
        team.record_outcome_with_usage("reader", result, external_bill(id))
            .await?;
    }
    let mut rows = Vec::new();
    while let Ok(event) = timeline.try_recv() {
        if let TeamTimelineData::WorkerSettled {
            member,
            status,
            run_id,
            usage,
        } = &event.data
        {
            let usage = usage.as_ref().ok_or("missing external bill")?;
            assert_eq!(usage.run_id(), run_id.as_deref());
            let report = usage.report().ok_or("missing typed report")?;
            assert_eq!(report.reported().total_tokens, Some(9));
            assert_eq!(report.budget_tokens(), Some(12));
            assert_eq!(report.estimated().and_then(|v| v.total_tokens), Some(7));
            rows.push(json!({"member":member, "status":status, "runId":run_id, "usage":report}));
        }
    }
    let expected: Value = serde_json::from_str(include_str!("../team_settlement.json"))?;
    assert_eq!(expected.get("settlements"), Some(&Value::Array(rows)));
    assert_eq!(before.usage, team.total_usage().await.usage);
    team.close().await?;
    Ok(())
}

fn reversed(result: Result<WaitReservation, Error>) -> Test<Value> {
    Ok(match result {
        Ok(_wait) => json!("released"),
        Err(Error::Tool { code, message }) => json!({ "code": code, "message": message }),
        Err(error) => return Err(error.into()),
    })
}

fn check_waits(result: [Value; 3]) -> Test {
    let expected: Value = serde_json::from_str(include_str!("../team_settlement.json"))?;
    assert_eq!(expected.get("reservations"), Some(&json!(result)));
    Ok(())
}

#[tokio::test]
async fn managed_reservations_are_released_independently() -> Test {
    let team = Team::builder(idle("lead")?, idle("worker")?)
        .options(TeamOptions {
            auto_lead_coordination: Some(false),
            ..Default::default()
        })
        .open()?;
    team.spawn(Task {
        name: "reader".into(),
        task: "Review.".into(),
        ..Default::default()
    })
    .await?;
    team.when_idle("reader").await?;
    team.when_idle("lead").await?;
    let first = team.begin_wait("lead", ["reader"]).await?;
    let second = team.begin_wait("lead", ["reader"]).await?;
    let both = reversed(team.begin_wait("reader", ["lead"]).await)?;
    drop(first);
    let one = reversed(team.begin_wait("reader", ["lead"]).await)?;
    drop(second);
    let none = reversed(team.begin_wait("reader", ["lead"]).await)?;
    team.close().await?;
    check_waits([both, one, none])
}

#[tokio::test]
async fn connected_members_reserve_waits_and_report_external_usage() -> Test {
    let team = AgentTeam::new("desk")?;
    let _group = team
        .define([
            DefinedAgentTeamMember::new(idle("lead")?),
            DefinedAgentTeamMember::new(idle("reader")?),
        ])
        .open()
        .await?;
    let first = team.begin_wait("lead", ["reader"])?;
    let second = team.begin_wait("lead", ["reader"])?;
    let both = reversed(team.begin_wait("reader", ["lead"]))?;
    drop(first);
    let one = reversed(team.begin_wait("reader", ["lead"]))?;
    drop(second);
    check_waits([both, one, reversed(team.begin_wait("reader", ["lead"]))?])?;

    let seen = Arc::new(Mutex::new(Vec::new()));
    let events = seen.clone();
    let _listener = team.subscribe(move |event| {
        if let AgentTeamEvent::Timeline(row) = event
            && let TeamTimelineData::WorkerSettled { usage: Some(bill), .. } = &row.data
        {
            events
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(bill.run_id().map(str::to_owned));
        }
        Ok(())
    })?;
    for id in ["external-a", "external-a", "external-b"] {
        team.record_outcome_with_usage("reader", AgentMemberOutcome::completed("done"), external_bill(id))
            .await?;
    }
    team.close().await?;
    let bills = seen.lock().unwrap_or_else(|e| e.into_inner());
    let ids = bills.iter().filter_map(Option::as_deref).collect::<Vec<_>>();
    assert_eq!(ids, ["external-a", "external-b"]);
    Ok(())
}
