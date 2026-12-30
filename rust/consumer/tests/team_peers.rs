//! A linked transport delivers remote tasks and messages through the same team mailbox as local work.
use ai_agent_sdk::{
    Agent, Cancel, Chunk, Error, Finish, ModelRequest, Team, model_stream,
    team::{
        AgentTeamEvent, Delivery, LinkAgentOptions, LinkedAgentResult, LinkedAgentSendInput, LinkedAgentTransport,
        MailboxOptions, SendMessageOptions, TeamOptions,
    },
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::Notify;

type Requests = Arc<Mutex<Vec<Value>>>;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

type Events = Arc<Mutex<Vec<String>>>;

#[derive(Clone)]
struct Transport(&'static str, Requests);

impl LinkedAgentTransport for Transport {
    fn protocol(&self) -> &str {
        "fixture"
    }
    fn agent_id(&self) -> &str {
        "peer"
    }

    async fn send(&mut self, input: LinkedAgentSendInput) -> Result<LinkedAgentResult, Error> {
        let mode = self.0;
        let log = &self.1;
        assert!(input.logger.is_none());
        let (heading, body) = input
            .content
            .split_first()
            .ok_or_else(|| Error::host("empty request"))?;
        assert_eq!(
            json!(heading),
            json!({"type":"text",
                "text":format!("A2A message {} from {}:", input.message_id, input.sender)})
        );
        let mut calls = log.lock().map_err(|_| Error::host("log"))?;
        calls.push(json!({"teamId":input.team_id,"sender":input.sender,
                "senderAgentId":input.sender_agent_id,"body":body}));
        match mode {
            "throw" => Err(Error::tool("offline")),
            "message" => Ok(LinkedAgentResult::message("ctx", "answer")),
            "task" => Ok(LinkedAgentResult::task("ctx", "t", "finished", true).state("completed")),
            _ => Ok(LinkedAgentResult::task("ctx", "t", "failure", false).state("failed")),
        }
    }
}

fn message(error: Error) -> Value {
    match error {
        Error::Tool { message, .. } | Error::Config { message } => json!(message),
        other => json!(other.to_string()),
    }
}

fn label(event: &AgentTeamEvent) -> Option<String> {
    match event {
        AgentTeamEvent::MemberLinked(peer) => Some(format!("member-linked {}", peer.name)),
        AgentTeamEvent::MemberRunStart(name) => Some(format!("member-run-start {name}")),
        AgentTeamEvent::MemberRunEnd(name, _) => Some(format!("member-run-end {name}")),
        AgentTeamEvent::MemberRunError(name, _) => Some(format!("member-run-error {name}")),
        AgentTeamEvent::MemberRunCancelled(name) => Some(format!("member-run-cancelled {name}")),
        AgentTeamEvent::MessageAccepted(row) => Some(format!("message-accepted {}", row.target)),
        _ => None,
    }
}

fn open(limit: u32, events: &Events) -> Result<Team, Error> {
    open_with_deadline(limit, events, None)
}

fn open_with_deadline(limit: u32, events: &Events, deadline: Option<u32>) -> Result<Team, Error> {
    let output = events.clone();
    let agent = Agent::builder("lead").model("offline", "gpt-6-luna").build()?;
    let session = agent.session().model_provider("offline", |_: ModelRequest| {
        model_stream([Chunk::text_end(0, "unused"), Chunk::Finish(Finish::Stop)])
    });
    Team::from_lead(session)
        .id("linked")
        .options(TeamOptions {
            max_members: Some(2),
            mailbox: MailboxOptions {
                max_messages: Some(2),
                operation_timeout_ms: deadline,
                max_linked_result_bytes: Some(limit),
                ..MailboxOptions::default()
            },
            ..TeamOptions::default()
        })
        .on_event(move |event| {
            if let Some(line) = label(event) {
                output.lock().unwrap_or_else(|e| e.into_inner()).push(line);
            }
            Ok(())
        })
        .open()
}

async fn send_both(team: &Team) -> Vec<Value> {
    let mut replies = Vec::new();
    for delivery in [Delivery::Quiet, Delivery::Wake] {
        let reply = match team.send_message(("lead", "remote"), "work", delivery).await {
            Ok(row) => json!({"status":row.status,"target":row.target,"result":row.result}),
            Err(error) => message(error),
        };
        replies.push(reply);
    }
    replies
}

async fn example(mode: &'static str) -> Test<Value> {
    let events = Events::default();
    let team = open(if mode == "limit" { 8 } else { 1024 }, &events)?;
    let requests = Requests::default();
    let peer = Transport(mode, requests.clone());
    let handle = team
        .link_agent(LinkAgentOptions::new("remote", peer.clone()).description("external"))
        .await?;
    let mut errors = Vec::new();
    for name in ["remote", "other"] {
        errors.push(message(
            team.link_agent(LinkAgentOptions::new(name, peer.clone()))
                .await
                .err()
                .ok_or("admitted")?,
        ));
    }
    let replies = send_both(&team).await;
    let history = team
        .messages()
        .await
        .into_iter()
        .map(|item| {
            assert_eq!(item.delivery, Delivery::Wake);
            json!({"targetAgentId":item.target_agent_id,"sender":item.sender,"delivery":"wakeup","result":item.result})
        })
        .collect::<Vec<_>>();
    let peer_view = handle.view().await?;
    let view = json!({"status":peer_view.status,"outcome":peer_view.outcome});
    assert_eq!(peer_view.description.as_deref(), Some("external"));
    let remote = team
        .snapshot()
        .await?
        .members
        .into_iter()
        .find(|row| row.name == "remote")
        .ok_or("remote bill")?;
    let usage = remote.usage.as_ref().map(|bill| bill.reported());
    handle.unlink().await?;
    team.link_agent(LinkAgentOptions::new("other", peer))
        .await?
        .unlink()
        .await?;
    team.close().await?;
    let calls = requests.lock().map_err(|_| "log")?;
    let events = events.lock().map_err(|_| "events")?;
    Ok(
        json!({"mode":mode,"errors":errors,"requests":*calls,"replies":replies,"history":history,
       "events":*events,"view":view,"usage":usage,"status":remote.status }),
    )
}

#[tokio::test]
async fn remote_receipts_and_link_capacity_match_typescript() -> Test {
    let expected: Value = serde_json::from_str(include_str!("team_peers.json"))?;
    let rows = expected.get("rows").and_then(Value::as_array).ok_or("rows")?;
    for (mode, row) in ["message", "task", "failed", "throw", "limit"].into_iter().zip(rows) {
        assert_eq!(&example(mode).await?, row);
    }
    Ok(())
}

#[derive(Default)]
struct Queue {
    seen: Mutex<Vec<String>>,
    signals: Mutex<Vec<Cancel>>,
    entered: Notify,
    release: Notify,
    slow: bool,
    follower: Notify,
}

struct Serial(Arc<Queue>);

impl LinkedAgentTransport for Serial {
    fn protocol(&self) -> &str {
        "fixture"
    }
    fn agent_id(&self) -> &str {
        "peer"
    }

    async fn send(&mut self, input: LinkedAgentSendInput) -> Result<LinkedAgentResult, Error> {
        self.0
            .signals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(input.signal);
        let data = serde_json::to_value(input.content.last()).map_err(|e| Error::host(e.to_string()))?;
        let text = data
            .get("text")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::host("missing text"))?;
        self.0.seen.lock().unwrap_or_else(|e| e.into_inner()).push(text.into());
        if text == "first" {
            self.0.entered.notify_one();
            self.0.release.notified().await;
        } else if self.0.slow {
            self.0.follower.notified().await;
        }
        Ok(LinkedAgentResult::message("c", "ok"))
    }
}

async fn post(team: &Team, signal: &Cancel, text: &str) -> Value {
    let result = team
        .send_message_with_options(
            ("lead", "remote"),
            text,
            SendMessageOptions {
                delivery: Delivery::Wake,
                cancel: signal.clone(),
            },
        )
        .await;
    match result {
        Ok(row) => json!(row.status),
        Err(Error::Cancelled { .. }) => json!("cancelled"),
        Err(error) => message(error),
    }
}

async fn queue(kind: &str) -> Test<Value> {
    let events = Events::default();
    let team = open(1024, &events)?;
    let facts = Arc::new(Queue {
        slow: kind == "slow",
        ..Queue::default()
    });
    let handle = team
        .link_agent(LinkAgentOptions::new("remote", Serial(facts.clone())))
        .await?;
    let signal = Cancel::new();
    let rest = async {
        facts.entered.notified().await;
        let last = async {
            let last = post(&team, &signal, "third").await;
            let before = facts.seen.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let refusal = if kind == "unlink" {
                handle.unlink().await.err().map(message)
            } else {
                None
            };
            if kind == "cancel" {
                signal.cancel("done");
            }
            facts.release.notify_one();
            (last, before, refusal)
        };
        tokio::join!(biased; post(&team,&signal,"second"),last)
    };
    let run = async {
        let reply = post(&team, &signal, "first").await;
        facts.follower.notify_one();
        reply
    };
    let (first, (second, (last, before, refusal))) = tokio::join!(run, rest);
    let retained = team.messages().await.len();
    let seen = facts.seen.lock().map_err(|_| "seen")?.clone();
    let aborted = facts
        .signals
        .lock()
        .map_err(|_| "signals")?
        .iter()
        .map(|s| s.reason().is_some())
        .collect::<Vec<_>>();
    team.close().await?;
    let events = events.lock().map_err(|_| "events")?;
    Ok(
        json!({"kind":kind,"refusal":refusal,"before":before,"seen":seen,"answers":[first,second,last],
        "aborted":aborted,"retained":retained,"events":*events}),
    )
}

#[tokio::test]
async fn queued_sends_cancel_or_complete_in_order_and_unlink_refuses_busy_peers() -> Test {
    let expected: Value = serde_json::from_str(include_str!("team_peers.json"))?;
    let rows = expected.get("queues").and_then(Value::as_array).ok_or("queues")?;
    for row in rows {
        let kind = row.get("kind").and_then(Value::as_str).ok_or("kind")?;
        assert_eq!(&tokio::time::timeout(Duration::from_secs(5), queue(kind)).await??, row);
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn operation_deadline_stops_the_transport_and_drops_the_reservation() -> Test {
    let events = Events::default();
    let team = open_with_deadline(1024, &events, Some(40))?;
    let facts = Arc::new(Queue::default());
    team.link_agent(LinkAgentOptions::new("remote", Serial(facts.clone())))
        .await?;
    let reason = team
        .send(("lead", "remote"), "first", Delivery::Wake)
        .await
        .err()
        .ok_or("unexpected reply")?;
    let retained = team.messages().await.len();
    let cancelled = facts
        .signals
        .lock()
        .map_err(|_| "signals")?
        .first()
        .is_some_and(|s| s.reason().is_some());
    team.close().await?;
    let rows = events.lock().map_err(|_| "events")?;
    let actual = json!({"reason":message(reason),"cancelled":cancelled,"retained":retained,"events":*rows});
    let expected: Value = serde_json::from_str(include_str!("team_peers.json"))?;
    assert_eq!(&actual, expected.get("deadline").ok_or("deadline")?);
    Ok(())
}

struct Logging;

impl LinkedAgentTransport for Logging {
    fn protocol(&self) -> &str {
        "fixture"
    }
    fn agent_id(&self) -> &str {
        "peer"
    }

    async fn send(&mut self, input: LinkedAgentSendInput) -> Result<LinkedAgentResult, Error> {
        use ai_agent_sdk::observability::LogLevel;
        let logger = input.logger.ok_or_else(|| Error::host("missing logger"))?;
        logger
            .log(LogLevel::Error, "dispatch")
            .map_err(|e| Error::host(e.to_string()))?;
        Ok(LinkedAgentResult::message("ctx", "answer"))
    }
}

#[tokio::test]
async fn runtime_logger_carries_peer_scope() -> Test {
    use ai_agent_sdk::observability::{BusOptions, MemoryObservationExporter, ObservationBus};
    let sink = MemoryObservationExporter::default();
    let bus = ObservationBus::new(BusOptions::default(), sink.clone())?;
    let runtime = ai_agent_sdk::Runtime::builder()
        .logger(bus.logger().field("operation", "send"))
        .model_provider("offline", |_: ModelRequest| {
            model_stream([Chunk::text_end(0, "unused"), Chunk::Finish(Finish::Stop)])
        })
        .build()?;
    let agent = Agent::builder("lead").model("offline", "gpt-6-luna").build()?;
    let team = Team::from_lead(runtime.session(&agent)).id("linked").open()?;
    team.link_agent(LinkAgentOptions::new("remote", Logging)).await?;
    let row = team.send_message(("lead", "remote"), "log", Delivery::Wake).await?;
    team.close().await?;
    runtime.close(Duration::from_secs(1)).await;
    bus.shutdown().await?;
    let events = sink.events()?;
    let fields = events
        .first()
        .and_then(|event| event.data.get("fields"))
        .ok_or("log scope")?;
    assert_eq!(
        fields,
        &json!({"operation":"send","teamId":"linked","member":"remote","messageId":row.message_id})
    );
    Ok(())
}
