//! Cancellation and disposal deadlines for attached team ports, replayed from TypeScript 0.1.19.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, Team, TeamBuilder, model_stream,
    team::{Delivery, LinkAgentOptions, LinkedAgentResult, LinkedAgentSendInput, LinkedAgentTransport, TeamOptions},
};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::Notify;

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Stalled(Arc<Notify>);

impl LinkedAgentTransport for Stalled {
    fn protocol(&self) -> &str {
        "test"
    }
    fn agent_id(&self) -> &str {
        "remote"
    }
    async fn send(&mut self, _: LinkedAgentSendInput) -> Result<LinkedAgentResult, Error> {
        self.0.notify_one();
        std::future::pending().await
    }
}
fn builder() -> Test<TeamBuilder> {
    let agent = Agent::builder("lead").model("offline", "gpt-6-luna").build()?;
    let session = agent.session().model_provider("offline", |_: ModelRequest| {
        model_stream([Chunk::text_end(0, "unused"), Chunk::Finish(Finish::Stop)])
    });
    Ok(Team::from_lead(session).id("offline"))
}
fn diagnostic<T>(result: Result<T, Error>) -> Test<Value> {
    match result {
        Ok(_) => Ok(Value::Null),
        Err(Error::Limit { code, message } | Error::TeamTimeout { code, message, .. }) => Ok(json!([code, message])),
        Err(Error::Config { message }) => Ok(json!([null, message])),
        Err(other) => Err(other.into()),
    }
}
fn expected() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("team_drain.json"))?)
}
#[tokio::test]
async fn reject_zero_cleanup_deadlines_before_opening() -> Test {
    let inputs = expected()?;
    let cases = inputs
        .get("limits")
        .and_then(Value::as_array)
        .ok_or("missing timeouts")?;
    assert_eq!(ai_agent_sdk::team::DEFAULT_WORKER_CLOSE_TIMEOUT_MS, 30_000);
    for (name, options) in [
        (
            "team.disposeTimeoutMs",
            TeamOptions {
                dispose_timeout_ms: Some(0),
                ..Default::default()
            },
        ),
        (
            "spawnTimeoutMs",
            TeamOptions {
                spawn_timeout_ms: Some(0),
                ..Default::default()
            },
        ),
        (
            "closeTimeoutMs",
            TeamOptions {
                close_timeout_ms: Some(0),
                ..Default::default()
            },
        ),
    ] {
        let row = cases
            .iter()
            .find(|v| v.get("option") == Some(&json!(name)))
            .ok_or("missing reference")?;
        assert_eq!(row.get("error"), Some(&diagnostic(builder()?.options(options).open())?));
    }
    for (name, team) in [
        (
            "workerTimeoutMs",
            builder()?.limits(ai_agent_sdk::team::Limits {
                worker_timeout_ms: Some(0),
                ..Default::default()
            }),
        ),
        (
            "observerTimeoutMs",
            builder()?.observer_timeout(std::time::Duration::ZERO),
        ),
    ] {
        let row = cases
            .iter()
            .find(|v| v.get("option") == Some(&json!(name)))
            .ok_or("missing timeout")?;
        assert_eq!(row.get("error"), Some(&diagnostic(team.open())?));
    }
    Ok(())
}

async fn end(team: &Team) -> Test<Value> {
    let cancel = diagnostic(team.cancel_member("peer").await)?;
    let close = diagnostic(team.close().await)?;
    let again = diagnostic(team.close().await)?;
    Ok(json!({"cancel":cancel,"close":close,"again":again}))
}

async fn close_while_sending(team: &Team, entered: &Notify) -> Test<Value> {
    let posted = team.send(("lead", "peer"), "work", Delivery::Wake);
    let wait = async {
        entered.notified().await;
        end(team).await
    };
    let (sent, answer) = tokio::join!(posted, wait);
    assert!(sent.is_err());
    answer
}

#[tokio::test]
async fn dispose_repeats_the_failure_of_an_unresponsive_member() -> Test {
    let cases = expected()?;
    for mode in ["idle", "remote"] {
        let expected = cases
            .get("cases")
            .and_then(Value::as_array)
            .and_then(|rows| rows.iter().find(|v| v.get("mode") == Some(&json!(mode))))
            .ok_or("missing recording")?;
        let team = builder()?
            .options(TeamOptions {
                dispose_timeout_ms: Some(25),
                ..Default::default()
            })
            .open()?;
        let entered = Arc::new(Notify::new());
        let link = team
            .link_agent(LinkAgentOptions::new("peer", Stalled(entered.clone())))
            .await?;
        let actual = if mode == "idle" {
            end(&team).await?
        } else {
            close_while_sending(&team, &entered).await?
        };
        for key in ["cancel", "close", "again"] {
            assert_eq!(expected.get(key), actual.get(key), "{mode} {key}");
        }
        assert!(link.view().await.is_err());
        let attach = team.link_agent(LinkAgentOptions::new("new", Stalled(entered))).await;
        assert_eq!(expected.get("disposed"), Some(&diagnostic(attach)?));
    }
    Ok(())
}

#[derive(Default)]
struct Monitor {
    entered: Notify,
    stopped: Notify,
    resume: Notify,
    dropped: Notify,
}

struct Guard(Arc<Monitor>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.dropped.notify_one();
    }
}

struct Cooperative(Arc<Monitor>);

impl LinkedAgentTransport for Cooperative {
    fn protocol(&self) -> &str {
        "probe"
    }
    fn agent_id(&self) -> &str {
        "remote"
    }
    async fn send(&mut self, input: LinkedAgentSendInput) -> Result<LinkedAgentResult, Error> {
        let _guard = Guard(self.0.clone());
        self.0.entered.notify_one();
        let reason = input.signal.cancelled().await.to_owned();
        self.0.stopped.notify_one();
        self.0.resume.notified().await;
        Err(Error::Cancelled { reason })
    }
}

const BOUND: std::time::Duration = std::time::Duration::from_secs(2);

#[tokio::test]
async fn cancel_waits_for_the_send_to_release_the_transport() -> Test {
    let team = builder()?.open()?;
    let monitor = Arc::new(Monitor::default());
    let link = team
        .link_agent(LinkAgentOptions::new("peer", Cooperative(monitor.clone())))
        .await?;
    let send = team.send(("lead", "peer"), "work", Delivery::Wake);
    let wait = async {
        monitor.entered.notified().await;
        let mut cancel = Box::pin(team.cancel_member_with_reason("peer", "stop reading"));
        tokio::select! {
            result = &mut cancel => return Err(format!("cancel returned before transport release: {result:?}").into()),
            () = monitor.stopped.notified() => {}
        }
        link.view().await?;
        monitor.resume.notify_one();
        cancel.await?;
        monitor.dropped.notified().await;
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    let (sent, stopped) = tokio::time::timeout(BOUND, async { tokio::join!(send, wait) }).await?;
    stopped?;
    assert!(matches!(sent,Err(Error::Cancelled {reason}) if reason == "stop reading"));
    team.cancel_member("peer").await?;
    team.close().await?;
    Ok(())
}

#[tokio::test]
async fn abandoning_the_first_close_still_drains_every_link() -> Test {
    let team = builder()?
        .options(TeamOptions {
            dispose_timeout_ms: Some(25),
            ..Default::default()
        })
        .open()?;
    let first = Arc::new(Monitor::default());
    let second = Arc::new(Monitor::default());
    for (name, monitor) in [("one", first.clone()), ("two", second.clone())] {
        team.link_agent(LinkAgentOptions::new(name, Cooperative(monitor)))
            .await?;
    }
    let a = team.send(("lead", "one"), "one", Delivery::Wake);
    let b = team.send(("lead", "two"), "two", Delivery::Wake);
    let dispose = async {
        tokio::join!(first.entered.notified(), second.entered.notified());
        let mut close = Box::pin(team.close());
        tokio::select! {
            result = &mut close => return Err(format!("early close: {result:?}").into()),
            _ = async { tokio::join!(first.stopped.notified(),second.stopped.notified()); } => {}
        }
        drop(close);
        first.resume.notify_one();
        let (again, last) = tokio::join!(team.close(), team.close());
        let timeout = again.as_ref().err().ok_or("deadline not reported")?;
        assert_eq!(timeout.unresponsive_members(), ["two"]);
        assert_eq!(last, again);
        let error = diagnostic(again)?;
        assert_eq!(error, diagnostic(last)?);
        assert_eq!(error.get(0), Some(&json!("TEAM_DISPOSE_TIMEOUT")));
        tokio::join!(first.dropped.notified(), second.dropped.notified());
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    let (one, two, closed) = tokio::time::timeout(BOUND, async { tokio::join!(a, b, dispose) }).await?;
    closed?;
    assert!(one.is_err() && two.is_err());
    Ok(())
}

fn waiting_session(monitor: Arc<Monitor>) -> Test<ai_agent_sdk::SessionBuilder> {
    let agent = Agent::builder("worker").model("offline", "gpt-6-luna").build()?;
    Ok(agent.session().model_provider("offline", move |request: ModelRequest| {
        let monitor = monitor.clone();
        let work = tokio::spawn(async move {
            let _guard = Guard(monitor.clone());
            monitor.entered.notify_one();
            monitor.resume.notified().await;
            assert_eq!(request.cancel.reason(), Some("team closed"));
            monitor.stopped.notify_one();
            Chunk::Finish(Finish::Stop)
        });
        futures_util::stream::once(async move { work.await.map_err(|error| Error::host(error.to_string())) })
    }))
}

#[tokio::test]
async fn worker_settling_during_transport_drain_keeps_its_close_reason_and_report() -> Test {
    let local = Arc::new(Monitor::default());
    let remote = Arc::new(Monitor::default());
    let team = Team::builder(waiting_session(local.clone())?, waiting_session(local.clone())?).open()?;
    let link = team
        .link_agent(LinkAgentOptions::new("peer", Cooperative(remote.clone())))
        .await?;
    let worker = team
        .spawn(ai_agent_sdk::team::Task {
            name: "local".into(),
            task: "wait".into(),
            ..Default::default()
        })
        .await?;
    let send = team.send(("lead", "peer"), "work", Delivery::Wake);
    let dispose = async {
        tokio::join!(local.entered.notified(), remote.entered.notified());
        let finish = async {
            remote.stopped.notified().await;
            local.resume.notify_one();
            local.dropped.notified().await;
            local.stopped.notified().await;
            remote.resume.notify_one();
        };
        let (closed, ()) = tokio::join!(team.close(), finish);
        closed?;
        let error = worker.result().await.err().ok_or("late worker ran past close")?;
        let expected = ai_agent_sdk::team::TeamError::Closed.to_string();
        assert!(
            matches!(&error, Error::Cancelled {reason} if reason == &expected),
            "{error:?}"
        );
        assert!(worker.last_report().is_some());
        assert!(link.view().await.is_err());
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    let (sent, closed) = tokio::time::timeout(BOUND, async { tokio::join!(send, dispose) }).await?;
    closed?;
    assert!(sent.is_err());
    Ok(())
}
