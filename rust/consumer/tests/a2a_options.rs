//! Injected clients, opaque request context and idempotent registration.
use ai_agent_sdk::{
    Agent, Team,
    a2a::{AgentCard, AgentLink, Client, ClientCall, ClientResponse, LinkOptions, RequestOptions, SendMessage},
    observability::{BusOptions, LogLevel, MemoryObservationExporter, ObservationBus},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn logging() -> Test<(ObservationBus, MemoryObservationExporter)> {
    let sink = MemoryObservationExporter::default();
    let mut options = BusOptions::default();
    options.minimum_log_level = LogLevel::Trace;
    Ok((ObservationBus::new(options, sink.clone())?, sink))
}
async fn logs(bus: &ObservationBus, sink: &MemoryObservationExporter) -> Test<Vec<Value>> {
    bus.shutdown().await?;
    let keys = ["integrationOperation", "kind", "status", "errorCode"];
    Ok(sink
        .events()?
        .iter()
        .filter_map(|event| event.data.get("fields"))
        .filter(|fields| fields.get("integrationFamily") == Some(&json!("a2a-client-link")))
        .map(|fields| json!(keys.map(|key| fields.get(key))))
        .collect())
}
type Calls = Arc<Mutex<Vec<Value>>>;
fn client(calls: Calls) -> Client {
    Client::new(move |call: ClientCall| {
        let calls = calls.clone();
        async move {
            assert_eq!(call.options.context.get::<u32>(), Some(&7));
            assert!(!call.streaming);
            assert_eq!(call.accepted_output_modes, ["text/plain", "application/json"]);
            let message = call.message;
            let metadata = json!({"teamId":message.team_id,"sender":message.sender,
                "senderAgentId":message.sender_agent_id});
            let entry = json!([
                message.message_id,
                message.context_id.unwrap_or_default(),
                metadata,
                call.options.service_parameters,
                call.options.signal.reason().is_some()
            ]);
            calls.lock().unwrap_or_else(|e| e.into_inner()).push(entry);
            Ok(ClientResponse::text("reply", "ctx", "OK"))
        }
    })
}
async fn send(factory: bool) -> Test<Value> {
    let (bus, sink) = logging()?;
    let calls = Calls::default();
    let mut options = LinkOptions::new("");
    options.streaming = Some(false);
    options.service_parameters.insert("x-tenant".into(), "demo".into());
    options.agent_id = (!factory).then(|| "peer".into());
    let transport = client(calls.clone());
    let builder = AgentLink::builder(options).logger(bus.logger());
    let mut link = if factory {
        let log = calls.clone();
        builder
            .agent_card(AgentCard::new("peer", "https://peer.example/rpc")?)
            .client_factory(move |card| async move {
                log.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(json!(["factory", card.name]));
                Ok(transport)
            })
    } else {
        builder.client(transport)
    }
    .connect()
    .await?;
    let mut results = vec![];
    for id in ["one", "two"] {
        let mut request = SendMessage::text("t", "lead", id, "ask");
        request.sender_agent_id = Some("chief".into());
        let mut options = RequestOptions::default();
        options.context.insert(7_u32);
        options.logger = Some(bus.logger());
        results.push(link.send_with_options(request, options).await?);
    }
    let evidence = logs(&bus, &sink).await?;
    let trace = calls.lock().map_err(|_| "calls")?;
    Ok(
        json!({"evidence":evidence,"calls":*trace,"results":results,"id":link.agent_id(),
        "card":link.agent_card().map(|c|&c.name)}),
    )
}
#[tokio::test]
async fn injected_client_and_factory_match_typescript() -> Test {
    let reference: Value = serde_json::from_str(include_str!("a2a_options.json"))?;
    for (name, factory) in [("direct", false), ("factory", true)] {
        assert_eq!(Some(&send(factory).await?), reference.get(name));
    }
    Ok(())
}
async fn registration(fail: bool) -> Test<Value> {
    let (bus, sink) = logging()?;
    let lead = Agent::builder("lead")
        .model("offline", "test")
        .instructions("Test only")
        .build()?;
    let session =
        lead.session().model_provider(
            "offline",
            |_: ai_agent_sdk::ModelRequest| ai_agent_sdk::model_stream([]),
        );
    let team = Team::from_lead(session).id("t").open()?;
    let mut options = LinkOptions::new("");
    options.agent_id = Some("remote".into());
    let linked = AgentLink::builder(options)
        .logger(bus.logger())
        .client(client(Calls::default()))
        .link(&team, "helper")
        .await?;
    assert!(linked.member().view().await.is_ok());
    if fail {
        team.close().await?;
    }
    let owner = (!fail).then_some(team);
    let reports = [linked.unlink_with_report().await, linked.unlink_with_report().await];
    linked.unlink().await?;
    assert!(linked.member().view().await.is_err());
    if let Some(team) = owner {
        team.close().await?;
    }
    let evidence = logs(&bus, &sink).await?;
    let removals = evidence
        .iter()
        .filter(|e| e.get(0) == Some(&json!("unlink")) && e.get(1) == Some(&json!("attempt-start")))
        .count();
    Ok(json!({"evidence":evidence,"reports":reports,"removals":removals}))
}
#[tokio::test]
async fn unlink_repeats_the_first_outcome_without_retrying() -> Test {
    let reference: Value = serde_json::from_str(include_str!("a2a_options.json"))?;
    for (name, fail) in [("ok", false), ("failed", true)] {
        assert_eq!(Some(&registration(fail).await?), reference.get(name));
    }
    Ok(())
}

#[tokio::test]
async fn injected_events_use_the_same_budget_and_cancellation() -> Test {
    use ai_agent_sdk::a2a::ClientEvent;
    let mut config = LinkOptions::new("");
    config.agent_id = Some("peer".into());
    config.max_stream_events = 1;
    config.streaming = Some(true);
    let calls = Calls::default();
    let log = calls.clone();
    let injected = Client::new(|call| async move {
        assert!(call.streaming);
        assert_eq!(
            call.options.service_parameters.get("x-tenant").map(String::as_str),
            Some("override")
        );
        let events = ["one", "two"].map(|id| Ok(ClientEvent::text(id, "ctx", "hello")));
        Ok(ClientResponse::stream(futures_util::stream::iter(events)))
    });
    config.service_parameters.insert("x-tenant".into(), "default".into());
    let mut link = AgentLink::builder(config)
        .client(injected)
        .on_stream_event(move |event| {
            log.lock().unwrap_or_else(|e| e.into_inner()).push(json!(event));
        })
        .connect()
        .await?;
    let mut options = RequestOptions::default();
    options.service_parameters.insert("x-tenant".into(), "override".into());
    let input = SendMessage::text("t", "lead", "m", "hello");
    let result = link.send_with_options(input.clone(), options.clone()).await;
    assert!(result.is_err_and(|e| e.0.contains("1-event limit")));
    options.signal.cancel("halt");
    let result = link.send_with_options(input, options).await;
    assert!(result.is_err_and(|e| e.0 == "halt"));
    assert_eq!(calls.lock().map_err(|_| "log")?.len(), 1);
    Ok(())
}
