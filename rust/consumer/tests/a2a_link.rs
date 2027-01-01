//! Public link, custom transport, task updates and the team transport.
use ai_agent_sdk::a2a::{
    A2aError, AgentCard, AgentLink, HttpRequest, HttpResponse, LinkOptions, PartContent, SendMessage, TaskPart,
};
use ai_agent_sdk::team::{LinkedAgentSendInput, LinkedAgentTransport};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex},
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Default)]
struct Records(Arc<Mutex<Vec<Value>>>);
impl Records {
    fn push(&self, value: Value) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(value);
    }
    fn values(&self) -> Test<Value> {
        Ok(json!(*self.0.lock().map_err(|_| "records")?))
    }
}
type Chunks = VecDeque<Vec<u8>>;
fn respond(request: HttpRequest, frames: &[Value], log: &Records) -> Result<HttpResponse<Chunks>, A2aError> {
    let mut packet: Value = serde_json::from_slice(request.body.as_deref().unwrap_or_default())?;
    let id = packet.get_mut("id").ok_or_else(|| A2aError("missing id".into()))?;
    let number = id.take();
    assert!(number.is_number());
    *id = json!("number");
    let headers = request.headers.into_iter().collect::<BTreeMap<_, _>>();
    log.push(json!({"method":request.method,"url":request.url,"headers":headers,"body":packet}));
    let mut body = String::new();
    for event in frames {
        let envelope = json!({"jsonrpc":"2.0","id":number,"result":event});
        body.push_str(&format!("data: {envelope}\n\n"));
    }
    Ok(HttpResponse {
        status: 200,
        headers: vec![("content-type".into(), "text/event-stream".into())],
        body: body.into_bytes().into_iter().map(|b| vec![b]).collect(),
    })
}
fn settings(mode: &str) -> LinkOptions {
    let mut options = LinkOptions::new("");
    options.agent_id = Some("remote".into());
    options.accepted_output_modes = Some(vec!["text/plain".into()]);
    options.require_https = true;
    options.history_length = Some(1);
    options.bearer("invented");
    options.service_parameters.insert("x-team".into(), "demo".into());
    options.max_stream_bytes = if mode == "bytes" { 1 } else { 10000 };
    options.max_stream_events = if mode == "events" { 2 } else { 6 };
    options
}

async fn run(mode: &str, record: &Value) -> Test<Value> {
    let card: AgentCard = serde_json::from_value(record.get("card").ok_or("card")?.clone())?;
    let frames = record.get("frames").and_then(Value::as_array).ok_or("frames")?.clone();
    let events = Records::default();
    let calls = Records::default();
    let event_log = events.clone();
    let call_log = calls.clone();
    let mut linked = AgentLink::builder(settings(mode))
        .agent_card(card)
        .on_stream_event(move |event| event_log.push(json!(event)))
        .fetch(move |request| std::future::ready(respond(request, &frames, &call_log)))
        .connect()
        .await?;
    let mut results = Vec::new();
    for id in ["m1", "m2"] {
        let mut input = SendMessage::text("team", "lead", id, "");
        input.sender_agent_id = Some("lead".into());
        input.parts = vec![
            TaskPart::new(PartContent::Text(id.into()), "text/plain"),
            TaskPart::new(PartContent::Url("https://peer.example/x".into()), "image/*"),
        ];
        match linked.send(input).await {
            Ok(reply) => results.push(json!(reply)),
            Err(e) => {
                results.push(json!(e.to_string()));
                break;
            }
        }
    }
    Ok(
        json!({"identity":[linked.agent_id(),linked.protocol()],"calls":calls.values()?,
        "events":events.values()?,"results":results}),
    )
}

#[tokio::test]
async fn attachment_headers_stream_projection_and_budgets_match_typescript() -> Test {
    let record: Value = serde_json::from_str(include_str!("a2a_link.json"))?;
    for mode in ["ok", "events", "bytes"] {
        let expected = record.get(mode).ok_or("missing case")?;
        let actual = run(mode, &record).await?;
        let identity = json!([expected.pointer("/roster/0/2"), expected.pointer("/roster/0/3")]);
        assert_eq!(actual.get("identity"), Some(&identity));
        for field in ["calls", "events", "results"] {
            assert_eq!(actual.get(field), expected.get(field), "{mode} {field}");
        }
    }
    Ok(())
}

fn team_input(id: &str) -> Test<LinkedAgentSendInput> {
    Ok(LinkedAgentSendInput {
        team_id: "team".into(),
        sender: "lead".into(),
        sender_agent_id: "lead".into(),
        message_id: id.into(),
        content: serde_json::from_value(json!([
            {"type":"text","text":id},
            {"type":"image","source":{"kind":"url","url":"https://peer.example/x"}}
        ]))?,
        signal: ai_agent_sdk::Cancel::new(),
        logger: None,
    })
}

#[tokio::test]
async fn team_send_preserves_sender_message_id_context_and_aborts_before_io() -> Test {
    let record: Value = serde_json::from_str(include_str!("a2a_link.json"))?;
    let card: AgentCard = serde_json::from_value(record.get("card").ok_or("card")?.clone())?;
    let frames = record.get("frames").and_then(Value::as_array).ok_or("frames")?.clone();
    let calls = Records::default();
    let evidence = Records::default();
    let log = calls.clone();
    let events = evidence.clone();
    let mut link = AgentLink::builder(settings("ok"))
        .agent_card(card)
        .fetch(move |request| std::future::ready(respond(request, &frames, &log)))
        .on_evidence(move |event| events.push(json!(event)))
        .connect()
        .await?;
    assert_eq!(LinkedAgentTransport::agent_id(&link), "remote");
    assert_eq!(LinkedAgentTransport::protocol(&link), "a2a/1.0");
    for id in ["m1", "m2"] {
        let reply = LinkedAgentTransport::send(&mut link, team_input(id)?).await?;
        assert!(reply.succeeded);
        assert_eq!(reply.task_id.as_deref(), Some("work"));
        assert_eq!(reply.context_id, "thread");
        assert_eq!(reply.text, "Hi Châu");
        assert_eq!(reply.state.as_deref(), Some("TASK_STATE_COMPLETED"));
    }
    let canceled = team_input("m3")?;
    canceled.signal.cancel("stop");
    assert!(LinkedAgentTransport::send(&mut link, canceled).await.is_err());
    assert_eq!(Some(calls.values()?), record.pointer("/ok/calls").cloned());
    let log = evidence.values()?;
    let end = log.as_array().and_then(|a| a.last()).ok_or("no evidence")?;
    assert_eq!(end.get("status"), Some(&json!("aborted")));
    assert_eq!(end.get("integrationOperation"), Some(&json!("send")));
    Ok(())
}

async fn redirect(record: &Value, allow: bool) -> Test<Value> {
    let card: AgentCard = serde_json::from_value(record.get("card").ok_or("card")?.clone())?;
    let frames = record.get("frames").and_then(Value::as_array).ok_or("frames")?.clone();
    let mut options = settings("ok");
    options.allow_redirects = allow;
    let requests = Records::default();
    let headers = Records::default();
    let urls = requests.clone();
    let log = headers.clone();
    let mut link = AgentLink::builder(options)
        .agent_card(card)
        .fetch(move |request| {
            urls.push(json!(request.url));
            let lookup = |name: &str| {
                request
                    .headers
                    .iter()
                    .find(|(key, _)| key == name)
                    .map(|(_, value)| value)
            };
            log.push(json!([lookup("authorization"), lookup("x-team")]));
            let reply = if request.url.starts_with("https://peer.example/") {
                Ok(HttpResponse {
                    status: 307,
                    headers: vec![("location".into(), "https://other.example/agent".into())],
                    body: VecDeque::new(),
                })
            } else {
                respond(request, &frames, &Records::default())
            };
            std::future::ready(reply)
        })
        .connect()
        .await?;
    let output = match link.send(single_message()).await {
        Ok(result) => {
            json!({"result":result,"headers":headers.values()?,"requests":requests.values()?})
        }
        Err(e) => {
            json!({"error":e.to_string(),"headers":headers.values()?,"requests":requests.values()?})
        }
    };
    Ok(output)
}

#[tokio::test]
async fn redirects_strip_authorization_before_contacting_another_origin() -> Test {
    let record: Value = serde_json::from_str(include_str!("a2a_link.json"))?;
    for (mode, allow) in [("blocked", false), ("followed", true)] {
        assert_eq!(record.get(mode), Some(&redirect(&record, allow).await?));
    }
    Ok(())
}

async fn dialect(record: &Value, binding: &str, old: bool, streaming: bool) -> Test<Value> {
    let mut card: AgentCard = serde_json::from_value(record.get("card").ok_or("card")?.clone())?;
    let interface = card.supported_interfaces.first_mut().ok_or("interface")?;
    interface.protocol_version = if old { "0.3" } else { "1.0" }.into();
    interface.protocol_binding = binding.into();
    interface.url = "https://peer.example/agent".into();
    let mut options = LinkOptions::new("");
    options.streaming = Some(streaming);
    options.legacy_compat = old;
    let calls = Records::default();
    let log = calls.clone();
    let mut link = AgentLink::builder(options)
        .agent_card(card)
        .fetch(move |request| std::future::ready(dialect_reply(request, old, streaming, &log)))
        .connect()
        .await?;
    let reply = link.send(single_message()).await?;
    Ok(json!({"calls":calls.values()?,"result":reply}))
}

fn dialect_reply(
    request: HttpRequest,
    old: bool,
    streaming: bool,
    log: &Records,
) -> Result<HttpResponse<Chunks>, A2aError> {
    let packet: Value = serde_json::from_slice(request.body.as_deref().unwrap_or_default())?;
    let headers = request.headers.into_iter().collect::<BTreeMap<_, _>>();
    log.push(json!({"method":request.method,"url":request.url,"headers":headers,"body":packet}));
    let role = if old { "agent" } else { "ROLE_AGENT" };
    let mut message = json!({"messageId":"reply","contextId":"thread","role":role,"parts":[{"text":"response"}]});
    if let Some(fields) = message.as_object_mut().filter(|_| old) {
        fields.insert("kind".into(), json!("message"));
        fields.insert("parts".into(), json!([{"kind":"text","text":"response"}]));
    }
    let body = if old {
        json!({"jsonrpc":"2.0","id":packet.get("id"),"result":message})
    } else {
        json!({"message":message})
    };
    let content = if streaming {
        format!("data: {body}\n\n")
    } else {
        body.to_string()
    };
    let mime = if streaming {
        "text/event-stream"
    } else {
        "application/json"
    };
    Ok(HttpResponse {
        status: 200,
        headers: vec![("content-type".into(), mime.into())],
        body: VecDeque::from([content.into_bytes()]),
    })
}

#[tokio::test]
async fn card_binding_and_compatibility_select_the_transport_envelope() -> Test {
    let record: Value = serde_json::from_str(include_str!("a2a_link.json"))?;
    for (mode, binding, old, stream) in [
        ("rest", "HTTP+JSON", false, false),
        ("restStream", "HTTP+JSON", false, true),
        ("old", "JSONRPC", true, false),
    ] {
        assert_eq!(record.get(mode), Some(&dialect(&record, binding, old, stream).await?));
    }
    Ok(())
}

#[tokio::test]
async fn declared_and_received_body_limits_cancel_the_reader_before_delivery() -> Test {
    let record: Value = serde_json::from_str(include_str!("a2a_link.json"))?;
    for (name, header) in [("declared", true), ("received", false)] {
        let mut options = settings("ok");
        options.max_transport_bytes = 10;
        let calls = Records::default();
        let events = Records::default();
        let stream_log = events.clone();
        let hook = calls.clone();
        let headers = if header {
            vec![("content-length".into(), "12".into())]
        } else {
            vec![]
        };
        let mut link = AgentLink::builder(options)
            .agent_card(serde_json::from_value(record.get("card").ok_or("card")?.clone())?)
            .on_stream_event(move |event| stream_log.push(json!(event)))
            .fetch(move |_| {
                let headers = headers.clone();
                let body = TrackedBody {
                    calls: hook.clone(),
                    bytes: VecDeque::from([b"data: ".to_vec(), b"xxxxxx".to_vec()]),
                };
                std::future::ready(Ok(HttpResponse {
                    status: 200,
                    headers,
                    body,
                }))
            })
            .connect()
            .await?;
        let error = link.send(single_message()).await.err().ok_or("accepted")?;
        assert_eq!(
            record.get(name),
            Some(&json!({"events":events.values()?,"error":error.to_string()}))
        );
        let expected = if header {
            json!(["cancel"])
        } else {
            json!(["read", "read", "cancel"])
        };
        assert_eq!(calls.values()?, expected);
    }
    Ok(())
}
struct TrackedBody {
    calls: Records,
    bytes: Chunks,
}
impl ai_agent_sdk::a2a::ResponseBody for TrackedBody {
    fn next_chunk(&mut self) -> ai_agent_sdk::a2a::ReadFuture<'_, Option<Vec<u8>>> {
        self.calls.push(json!("read"));
        Box::pin(std::future::ready(Ok(self.bytes.pop_front())))
    }
    fn cancel(&mut self) -> ai_agent_sdk::a2a::ReadFuture<'_, ()> {
        self.calls.push(json!("cancel"));
        Box::pin(std::future::ready(Ok(())))
    }
}

fn single_message() -> SendMessage {
    let mut input = SendMessage::text("t", "a", "m", "x");
    input.sender_agent_id = Some("a".into());
    input
}

#[tokio::test]
async fn deadline_includes_waiting_for_response_headers() -> Test {
    let record: Value = serde_json::from_str(include_str!("a2a_link.json"))?;
    let mut options = settings("ok");
    options.timeout_ms = 15;
    let mut link = AgentLink::builder(options)
        .agent_card(serde_json::from_value(record.get("card").ok_or("card")?.clone())?)
        .fetch(|_| std::future::pending::<Result<HttpResponse<VecDeque<Vec<u8>>>, A2aError>>())
        .connect()
        .await?;
    let error = link.send(single_message()).await.err().ok_or("missing deadline")?;
    assert_eq!(record.get("deadline"), Some(&json!(error.0)));
    Ok(())
}

#[test]
fn numeric_data_reaches_the_agent_as_the_senders_json_text() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("companion_numbers.json"))?;
    let mut data = fixture.get("data").ok_or("missing data")?.clone();
    // A Rust measurement may be integral even though its source type is f64.
    *data.get_mut("count").ok_or("missing count")? = json!(1.0);
    let mut message = SendMessage::text("team", "user", "numeric", "");
    message
        .parts
        .push(TaskPart::new(PartContent::Data(data), "application/json"));
    assert_eq!(fixture.get("calls"), Some(&json!([message.content()])));
    Ok(())
}
