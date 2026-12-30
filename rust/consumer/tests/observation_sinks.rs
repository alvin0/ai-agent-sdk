//! Verify persisted events, receipts and the HTTP protocol on an offline batch.
mod login_home;
#[path = "provider_peer/read.rs"]
mod peer;

use ai_agent_sdk::observability::{
    FetchObservationExporter, FetchOptions, JournalOptions, JsonlObservationExporter, ObservationDeliveryBatch,
    ObservationExporter, recover_runtime_observation_journal,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{error::Error, io::Write, time::Duration};
use tokio::{io::AsyncWriteExt, net::TcpListener, time::timeout};

type Test<T = ()> = Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
struct Fixture {
    batch: ObservationDeliveryBatch,
    remote: Value,
    journal: Value,
}

#[tokio::test]
async fn journal_replays_and_repairs_the_typescript_batch() -> Test {
    let Fixture {
        batch,
        journal: expected,
        ..
    } = serde_json::from_str(include_str!("observation_sinks.json"))?;
    let home = login_home::Home::create()?;
    let journal = JsonlObservationExporter::open(JournalOptions::audit(&home.0)).await?;
    let ack = journal.export(&batch).await?;
    let replay = journal.export(&batch).await?;
    let mut changed = batch.clone();
    let event = changed.events.first_mut().ok_or("missing event")?;
    event.data.insert("text".to_owned(), json!("changed"));
    let failure = journal
        .export(&changed)
        .await
        .err()
        .ok_or("duplicate accepted")?
        .to_string();
    journal.shutdown().await?;
    let initial = recover_runtime_observation_journal(&home.0).await?;
    let last = initial.records.last().ok_or("no terminal record")?;
    let path = home.0.join("runtime-delivery").join(&last.segment);
    let mut file = std::fs::OpenOptions::new().append(true).open(path)?;
    file.write_all(b"{\"torn\":")?;
    drop(file);
    let repaired = recover_runtime_observation_journal(&home.0).await?;
    let before = initial.records.iter().map(|row| &row.item).collect::<Vec<_>>();
    let after = repaired.records.iter().map(|row| &row.item).collect::<Vec<_>>();
    let report = json!({"ack":ack,"replay":replay,"failure":failure,"initial":before,"items":after,
        "truncated":repaired.truncated_segments.len(),"quarantined":repaired.quarantined_segments.len()});
    assert_eq!(report, expected);
    let journal = JsonlObservationExporter::open(JournalOptions::audit(&home.0)).await?;
    assert_eq!(journal.export(&batch).await?, ack);
    journal.shutdown().await?;
    assert_eq!(recover_runtime_observation_journal(&home.0).await?.records.len(), 2);
    Ok(())
}

async fn serve(listener: TcpListener) -> Test<Value> {
    let (mut socket, _) = listener.accept().await?;
    let mut request = peer::request(&mut socket).await?;
    for name in ["host", "content-length", "accept"] {
        request.headers.remove(name);
    }
    socket
        .write_all(b"HTTP/1.1 204 No Content\r\nconnection: close\r\n\r\n")
        .await?;
    Ok(
        json!({"url":format!("https://telemetry.example.test{}",request.path),"method":"POST",
        "headers":request.headers,"body":request.body}),
    )
}

async fn compare() -> Test {
    let Fixture {
        batch,
        remote: mut expected,
        ..
    } = serde_json::from_str(include_str!("observation_sinks.json"))?;
    let body = expected.pointer_mut("/calls/0/body").ok_or("missing request body")?;
    *body = serde_json::from_str(body.as_str().ok_or("body not string")?)?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/v1/runtime", listener.local_addr()?);
    assert!(FetchObservationExporter::new(FetchOptions::new(&url)).is_err());
    let mut options = FetchOptions::new(url);
    options.allow_insecure_http = true;
    options.headers.insert("x-purpose".into(), "tests".into());
    let exporter = FetchObservationExporter::new(options)?;
    let run = async { Ok::<_, Box<dyn Error>>(exporter.export(&batch).await?) };
    let (ack, request) = tokio::try_join!(run, serve(listener))?;
    assert_eq!(json!({"calls":[request],"ack":ack}), expected);
    Ok(())
}

#[tokio::test]
async fn loopback_fetch_headers_body_and_ack_match_typescript() -> Test {
    timeout(Duration::from_secs(5), compare()).await?
}

#[tokio::test]
async fn memory_exporter_keeps_all_acknowledged_run_records() -> Test {
    let Fixture { batch, .. } = serde_json::from_str(include_str!("observation_sinks.json"))?;
    let exporter = ai_agent_sdk::observability::MemoryObservationExporter::default();
    assert!(!batch.run_records.is_empty());
    assert_eq!(exporter.export(&batch).await?, batch.acknowledge());
    assert_eq!(json!(exporter.batches()?), json!([batch]));
    Ok(())
}
