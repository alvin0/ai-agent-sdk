//! An application addresses a named team directly, without a managed lead.
#[path = "team_operations/cancellation.rs"]
mod cancellation;
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, model_stream,
    team::{
        AgentTeam, AgentTeamEvent, AgentTeamOptions, DefinedAgentTeam, DefinedAgentTeamMember, Delivery,
        MailboxOverflow, TeamTimelineData,
    },
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<Value>>>;

fn record(log: &Log, value: Value) {
    log.lock().unwrap_or_else(|err| err.into_inner()).push(value);
}

fn fixture(field: &str) -> Test<Value> {
    let v: Value = serde_json::from_str(include_str!("team_operations.json"))?;
    v.get(field).cloned().ok_or_else(|| "missing recording".into())
}

fn agent(name: &str) -> Result<Agent, Error> {
    Agent::builder(name)
        .model("offline", "gpt-6-luna")
        .instructions("check")
        .compaction(None)
        .build()
}

fn member(name: &str, requests: Log) -> Result<DefinedAgentTeamMember, Error> {
    let session = agent(name)?
        .session()
        .model_provider("offline", move |request: ModelRequest| {
            record(
                &requests,
                json!({"roles":request.messages.iter().map(|m|&m.role).collect::<Vec<_>>(),
            "max":request.max_tokens}),
            );
            model_stream([
                Chunk::text_start(0),
                Chunk::delta(0, "ok"),
                Chunk::text_end(0, "ok"),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::Stop),
            ])
        });
    Ok(DefinedAgentTeamMember::new(session)
        .description("reader")
        .conversation_id(format!("{name}-chat")))
}

async fn group(team: &AgentTeam, log: Log) -> Result<DefinedAgentTeam, Error> {
    team.define([member("lead", log.clone())?, member("worker", log)?])
        .open()
        .await
}

fn result<T>(value: Result<T, Error>) -> String {
    match value {
        Ok(_) => "accepted".to_owned(),
        Err(Error::Tool { message, .. }) | Err(Error::Config { message }) => message,
        Err(error) => error.to_string(),
    }
}

async fn bounded(options: AgentTeamOptions) -> Result<(), Error> {
    let team = AgentTeam::builder("desk").options(options).open()?;
    group(&team, Log::default()).await?;
    team.send_message("lead", "worker", "first").await?;
    team.send_message("lead", "worker", "second").await?;
    team.close().await
}

#[tokio::test]
async fn roster_metadata_mailbox_and_timer_limits_match_the_public_constructor() -> Test {
    let mut rows = Vec::new();
    let cases: [fn(&mut AgentTeamOptions); 10] = [
        |o| o.max_members = Some(1),
        |o| o.mailbox.max_metadata_bytes = Some(3),
        |o| o.mailbox.max_messages = Some(0),
        |o| o.mailbox.max_message_bytes = Some(16),
        |o| o.mailbox.max_mailbox_bytes = Some(32),
        |o| o.mailbox.max_messages = Some(1),
        |o| o.mailbox.min_wait_timeout_ms = Some(0),
        |o| o.observer_timeout_ms = Some(0),
        |o| o.dispose_timeout_ms = Some(0),
        |o| o.mailbox.operation_timeout_ms = Some(0),
    ];
    for configure in cases {
        let mut options = AgentTeamOptions::default();
        configure(&mut options);
        rows.push(result(bounded(options).await));
    }
    assert_eq!(json!(rows), fixture("bounds")?);
    Ok(())
}

fn capture(log: &Log, event: &AgentTeamEvent, full: bool) -> Result<(), Error> {
    let label = match event {
        AgentTeamEvent::Timeline(_) if !full => return Ok(()),
        AgentTeamEvent::Timeline(row) => match row.data {
            TeamTimelineData::WorkerSettled { .. } => "worker-settled",
            TeamTimelineData::MemberClosed { .. } => "member-closed",
            _ => "other timeline",
        },
        AgentTeamEvent::MemberAttached(_) => "member-attached",
        AgentTeamEvent::MessageAccepted(_) => "message-accepted",
        AgentTeamEvent::MemberRunStart(_) => "member-run-start",
        AgentTeamEvent::MemberRunEnd(..) => "member-run-end",
        AgentTeamEvent::MemberRunCancelled(_) => "member-run-cancelled",
        AgentTeamEvent::TeamDisposed(_) => "team-disposed",
        _ => "unexpected",
    };
    record(log, json!(label));
    Ok(())
}

async fn roster(team: &AgentTeam) -> Test<Value> {
    let rows = team.members().await?;
    Ok(json!(
        rows.iter()
            .map(|m| json!([m.name(), m.role(), m.status()]))
            .collect::<Vec<_>>()
    ))
}

fn delivery(value: Delivery) -> &'static str {
    match value {
        Delivery::Quiet => "quiet",
        Delivery::Wake => "wakeup",
    }
}

#[tokio::test]
async fn quiet_mail_host_wakes_and_subscriptions_preserve_order_and_ownership() -> Test {
    let events = Log::default();
    let agent = Log::default();
    let observed = Log::default();
    let log = Log::default();
    let mut options = AgentTeamOptions {
        depth: 1,
        parent_team_id: Some("root".into()),
        ..Default::default()
    };
    options.mailbox.max_messages = Some(1);
    options.mailbox.overflow = MailboxOverflow::EvictOldest;
    let (all, local, some) = (events.clone(), agent.clone(), observed.clone());
    let team = AgentTeam::builder("desk")
        .options(options)
        .on_event(move |event| capture(&all, event, true))
        .on_agent_event(move |name, event| {
            record(&local, json!(format!("{name}/{}", event.kind())));
            std::future::ready(Ok(()))
        })
        .open()?;
    group(&team, log.clone()).await?;
    let subscription = team.subscribe(move |e| capture(&some, e, true))?;
    let quiet = team.send_message("lead", "worker", "first").await?;
    team.when_idle("worker").await?;
    let before = log.lock().map_err(|_| "log")?.len();
    let receipt = team.followup("lead", "worker", "second").await?;
    team.when_idle("worker").await?;
    drop(subscription);
    let accepted = team
        .messages()
        .await
        .into_iter()
        .map(|m| json!([m.sender, m.target, delivery(m.delivery), m.content.last()]))
        .collect::<Vec<_>>();
    let snapshot = team.snapshot().await?;
    let active = roster(&team).await?;
    team.send_message("lead", "worker", "third").await?;
    team.wake("worker").await?;
    team.when_idle("worker").await?;
    let unknown = result(team.when_idle("absent").await);
    let same = result(team.followup("lead", "lead", "self").await);
    team.detach("worker").await?;
    let detached = roster(&team).await?;
    let gone = result(team.wake("worker").await);
    team.close().await?;
    let history = log.lock().map_err(|_| "log")?;
    let requests: Vec<_> = history.iter().filter_map(|m| m.get("roles")).collect();
    let actual = json!({"before":before,"receipt":[delivery(quiet.delivery),delivery(receipt.delivery),
       receipt.target,receipt.status],"accepted":accepted,"requests":requests,"active":active,
       "detached":detached,"unknown":unknown,"self":same,"gone":gone,
       "ancestry":[snapshot.parent_team_id,snapshot.depth],"events":*events.lock().map_err(|_|"log")?,
       "observed":*observed.lock().map_err(|_|"log")?,"agent":*agent.lock().map_err(|_|"log")?});
    assert_eq!(actual, fixture("delivery")?);
    Ok(())
}

#[tokio::test]
async fn connected_sessions_stream_with_run_options_and_own_their_history() -> Test {
    let log = Log::default();
    let team = AgentTeam::new("desk")?;
    let group = group(&team, log.clone()).await?;
    let port = group.session("worker")?;
    let mut stream = port.stream("hello").with_max_tokens(17)?;
    let mut events = Vec::new();
    while let Some(event) = stream.next().await {
        events.push(event?.kind());
    }
    let history = port.history().await?.iter().map(|m| m.role.clone()).collect::<Vec<_>>();
    let snapshot = port.snapshot().await?;
    let id = port.conversation_id().await?;
    let compacted = result(port.compact(Duration::from_secs(1)).await);
    port.reset().await?;
    let reset = port.history().await?.len();
    team.close().await?;
    let calls = log.lock().map_err(|_| "calls")?;
    let max = calls.first().and_then(|r| r.get("max"));
    assert_eq!(
        json!({"events":events,"history":history,"max":max,"id":id,
      "agent":snapshot.agent_id(),"compacted":compacted,"reset":reset}),
        fixture("session")?
    );
    Ok(())
}

async fn blocked(manual: bool) -> Test<Value> {
    let mut options = AgentTeamOptions::default();
    options.mailbox.operation_timeout_ms = Some(if manual { 5000 } else { 100 });
    let events = Log::default();
    let listener = events.clone();
    let team = AgentTeam::builder("desk")
        .options(options)
        .on_event(move |e| capture(&listener, e, false))
        .open()?;
    let entered = Arc::new(tokio::sync::Notify::new());
    let ready = entered.clone();
    let session = agent("worker")?
        .session()
        .model_provider("offline", move |_: ModelRequest| {
            ready.notify_one();
            futures_util::stream::pending::<Result<Chunk, Error>>()
        });
    team.define([member("lead", Log::default())?, DefinedAgentTeamMember::new(session)])
        .open()
        .await?;
    team.followup("lead", "worker", "start").await?;
    entered.notified().await;
    let busy = result(team.detach("worker").await);
    if manual {
        team.cancel("worker").await?;
    }
    team.when_idle("worker").await?;
    let status = roster(&team).await?;
    team.close().await?;
    let events = events.lock().map_err(|_| "log")?;
    Ok(json!({"busy":busy,"status":status,"events":*events}))
}

#[tokio::test(start_paused = true)]
async fn cancellation_and_operation_deadline_clear_queued_work_before_idle() -> Test {
    for (manual, field) in [(true, "cancel"), (false, "deadline")] {
        let observed = tokio::time::timeout(Duration::from_secs(2), blocked(manual)).await??;
        assert_eq!(observed, fixture(field)?);
    }
    Ok(())
}

use ai_agent_sdk::team::{LinkAgentOptions, LinkedAgentResult, LinkedAgentSendInput, LinkedAgentTransport};
struct Remote(Log);

impl LinkedAgentTransport for Remote {
    fn protocol(&self) -> &str {
        "example"
    }
    fn agent_id(&self) -> &str {
        "linked"
    }
    async fn send(&mut self, input: LinkedAgentSendInput) -> Result<LinkedAgentResult, Error> {
        for field in [input.team_id, input.sender, input.sender_agent_id] {
            record(&self.0, json!(field));
        }
        Ok(LinkedAgentResult::message("ctx", "received"))
    }
}

#[tokio::test]
async fn local_members_can_address_a_link_and_release_the_idle_transport() -> Test {
    let team = AgentTeam::new("desk")?;
    group(&team, Log::default()).await?;
    let calls = Log::default();
    let mut link = LinkAgentOptions::new("peer", Remote(calls.clone()));
    link.description = Some("remote".to_owned());
    let handle = team.link_agent(link).await?;
    let before = roster(&team).await?;
    let quiet = result(team.send_message("lead", "peer", "no").await);
    let receipt = team.followup("worker", "peer", "remote").await?;
    team.when_idle("peer").await?;
    handle.unlink().await?;
    handle.unlink().await?;
    let after = roster(&team).await?;
    team.close().await?;
    let actual = json!({"before":before,"after":after,"quiet":quiet,"result":receipt.result,
        "calls":*calls.lock().map_err(|_|"log")?});
    assert_eq!(actual, fixture("link")?);
    Ok(())
}

async fn hold_end(
    event: ai_agent_sdk::Event,
    ready: Arc<tokio::sync::Notify>,
    until: Arc<tokio::sync::Notify>,
) -> Result<(), Error> {
    if event.kind() == "agent-end" {
        ready.notify_one();
        until.notified().await;
    }
    Ok(())
}

#[tokio::test]
async fn terminal_listener_sees_the_settlement_but_idle_waits_for_delivery() -> Test {
    use tokio::sync::Notify;
    let hold = Arc::new(Notify::new());
    let entered = Arc::new(Notify::new());
    let (until, ready) = (hold.clone(), entered.clone());
    let options = AgentTeamOptions {
        dispose_timeout_ms: Some(80),
        ..Default::default()
    };
    let team = AgentTeam::builder("desk")
        .options(options)
        .on_agent_event(move |_, event| hold_end(event, ready.clone(), until.clone()))
        .open()?;
    group(&team, Log::default()).await?;
    team.followup("lead", "worker", "go").await?;
    entered.notified().await;
    let mut idle = std::pin::pin!(team.when_idle("worker"));
    let early = tokio::select! {biased; result=&mut idle=>{ result?; true }, ()=tokio::task::yield_now()=>false};
    let members = team.members().await?;
    let status = members.last().ok_or("missing member")?.status();
    let busy = result(team.detach("worker").await);
    let cancellation = match team.cancel("worker").await {
        Err(Error::TeamTimeout { code, message, .. }) => format!("{code} {message}"),
        reply => result(reply),
    };
    hold.notify_one();
    if !early {
        idle.await?;
    }
    team.close().await?;
    assert_eq!(
        json!({"before":[early,status],"done":true,"busy":busy,"cancellation":cancellation}),
        fixture("observing")?
    );
    Ok(())
}
