//! Static write scopes are coordination hints, not filesystem permissions.
use ai_agent_sdk::{
    Agent, Error, ModelRequest, Team,
    team::{Limits, Task, TeamOptions, WriteScopePolicy},
};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::Notify;

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn job(name: &str) -> Task {
    Task {
        name: name.into(),
        task: "check".into(),
        writes: vec!["src/index.ts".into()],
        ..Default::default()
    }
}

async fn overlap(policy: WriteScopePolicy) -> Test<Value> {
    let gate = Arc::new(Notify::new());
    let ready = gate.clone();
    let lead = Agent::builder("lead")
        .model("p", "test")
        .instructions("check")
        .build()?;
    let team = Team::from_lead(lead.session().model_provider("p", move |_: ModelRequest| {
        ready.notify_one();
        futures_util::stream::pending()
    }))
    .limits(Limits {
        workers: Some(2),
        ..Default::default()
    })
    .options(TeamOptions {
        write_scope_policy: policy,
        ..Default::default()
    })
    .open()?;
    let _worker = team.spawn(job("alpha")).await?;
    tokio::time::timeout(std::time::Duration::from_secs(2), gate.notified()).await?;
    let value = match team.spawn(job("beta")).await {
        Ok(worker) => json!(worker.warnings()),
        Err(Error::Tool { code, message }) => {
            assert_eq!(code, "TEAM_WRITE_SCOPE_CONFLICT");
            json!(message)
        }
        Err(other) => return Err(other.into()),
    };
    team.close().await?;
    Ok(value)
}

#[tokio::test]
async fn overlapping_writes_reject_warn_or_pass_while_the_first_worker_is_active() -> Test {
    let cases: Value = serde_json::from_str(include_str!("write_scope.json"))?;
    for name in ["reject", "warn", "off"] {
        let policy = WriteScopePolicy::from_name(name).ok_or("unknown policy")?;
        let expected = cases.get(name).ok_or("case")?;
        let expected = if name == "reject" {
            expected.get("message").ok_or("diagnostic")?
        } else {
            expected
        };
        assert_eq!(&overlap(policy).await?, expected);
    }
    Ok(())
}
