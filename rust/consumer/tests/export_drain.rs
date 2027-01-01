//! Background delivery, timeouts and independent acknowledgements of several exporters.
use ai_agent_sdk::observability::{
    BusOptions, DeliveryError, DeliveryMode, ExportAck, ExportRequirement, ObservationBoundary, ObservationBus,
    ObservationDeliveryBatch, ObservationEvent, ObservationExporter, ObservationExporterRegistration,
};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::time::{sleep, timeout};
const AT: &str = "2026-12-04T03:00:00.000Z";
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn event(n: u32, priority: &str) -> Test<ObservationEvent> {
    Ok(serde_json::from_value(json!({
        "schemaVersion":1,"eventId":format!("{n:032}"),"sequence":n,"name":"sdk.model.call",
        "phase":"point","priority":priority,"monotonicMs":n,"occurredAt":AT,
        "resource":{"sdkName":"ai-agent-sdk","sdkVersion":"test","runtime":"node"},
        "correlation":{"traceId":"a".repeat(32),"spanId":"b".repeat(16),"parentSpanId":null,"runId":"run"},
        "data":{"prompt":"hello","authorization":"fixture","count":n}
    }))?)
}

type Calls = Arc<Mutex<Vec<Value>>>;

struct Recorder {
    id: &'static str,
    calls: Calls,
    n: AtomicUsize,
}
impl Recorder {
    fn register(id: &'static str, calls: &Calls, required: bool) -> ObservationExporterRegistration {
        let (requirement, boundary) = if required {
            (ExportRequirement::Required, ObservationBoundary::LocalDurable)
        } else {
            (ExportRequirement::BestEffort, ObservationBoundary::None)
        };
        let exporter = Self {
            id,
            calls: calls.clone(),
            n: AtomicUsize::new(0),
        };
        ObservationExporterRegistration::new(id, exporter, requirement, boundary)
    }
    fn record(&self, event: Value) -> Result<(), DeliveryError> {
        self.calls
            .lock()
            .map_err(|_| DeliveryError::new("record failed"))?
            .push(event);
        Ok(())
    }
}

impl ObservationExporter for Recorder {
    fn supports_boundary(&self, _: ObservationBoundary) -> bool {
        true
    }
    async fn export(&self, batch: &ObservationDeliveryBatch) -> Result<ExportAck, DeliveryError> {
        let events = batch
            .events
            .iter()
            .map(|e| {
                if e.name == "sdk.observer.failure" {
                    json!("error")
                } else {
                    json!(e.sequence)
                }
            })
            .collect::<Vec<_>>();
        self.record(json!([self.id, events]))?;
        let count = self.n.fetch_add(1, Ordering::Relaxed);
        match (self.id, count) {
            ("slow", 1) => std::future::pending().await,
            ("slow", _) => Ok(batch.acknowledge()),
            (_, 0) => Err(DeliveryError::new("unavailable")),
            _ => Ok(batch.acknowledge()),
        }
    }
    async fn shutdown(&self) -> Result<(), DeliveryError> {
        self.record(json!(["shutdown", self.id]))
    }
}

fn history(calls: &Calls) -> Test<Vec<Value>> {
    Ok(calls.lock().map_err(|_| "history")?.clone())
}
fn fixture() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("export_drain.json"))?)
}

async fn deadline(closing: bool) -> Test<Value> {
    let calls = Calls::default();
    let mut options = BusOptions::default();
    options.flush_timeout_ms = Some(40);
    options.shutdown_timeout_ms = Some(40);
    options.max_batch_events = Some(1);
    let registrations = vec![Recorder::register("slow", &calls, true)];
    let bus = ObservationBus::from_exporters(options, DeliveryMode::Reliable, registrations)?;
    bus.capture(&event(1, "critical")?)?;
    bus.capture(&event(2, "critical")?)?;
    let result = if closing {
        bus.shutdown().await?
    } else {
        bus.flush().await?
    };
    let health = bus.health()?;
    let close = bus.shutdown().await?;
    assert_eq!(bus.shutdown().await?, close);
    let message = bus.flush().await.err().ok_or("accepted after closing")?.message;
    Ok(
        json!({"result":result,"flushTimeouts":health.flush_timeouts,"exporterFailures":health.exporter_failures,
        "close":close,"message":message,"calls":history(&calls)?}),
    )
}

#[tokio::test]
async fn flush_and_shutdown_return_progress_at_the_deadline() -> Test {
    for (closing, key) in [(false, "flush"), (true, "shutdown")] {
        assert_eq!(
            fixture()?.get(key),
            Some(&timeout(Duration::from_secs(3), deadline(closing)).await??)
        );
    }
    Ok(())
}

#[tokio::test]
async fn checkpoints_retry_required_work_and_drop_failed_best_effort_batches() -> Test {
    let calls = Calls::default();
    let registrations = vec![
        Recorder::register("primary", &calls, true),
        Recorder::register("mirror", &calls, false),
    ];
    let bus = ObservationBus::from_exporters(BusOptions::default(), DeliveryMode::Reliable, registrations)?;
    let first = bus.checkpoint(&event(1, "critical")?).await?;
    let second = bus.checkpoint(&event(2, "critical")?).await?;
    let close = bus.shutdown().await?;
    let report = json!({"first":first,"second":second,"close":close,"calls":history(&calls)?});
    assert_eq!(fixture()?.get("multiple"), Some(&report));
    Ok(())
}

#[tokio::test]
async fn full_batches_retry_in_the_background_and_pace_failures() -> Test {
    let calls = Calls::default();
    let mut options = BusOptions::default();
    options.max_batch_events = Some(2);
    let sink = Recorder::register("automatic", &calls, false);
    let bus = ObservationBus::from_exporters(options, DeliveryMode::Operational, vec![sink])?;
    bus.capture(&event(1, "normal")?)?;
    sleep(Duration::from_millis(1)).await;
    let below = history(&calls)?.len();
    bus.capture(&event(2, "normal")?)?;
    sleep(Duration::from_millis(10)).await;
    let tentative = bus.health()?.exporter_failures;
    timeout(Duration::from_secs(3), async {
        while bus.health()?.exported != 2 {
            sleep(Duration::from_millis(2)).await;
        }
        Ok::<_, DeliveryError>(())
    })
    .await??;
    let close = bus.shutdown().await?;
    let report = json!({"below":below,"tentative":tentative,"calls":history(&calls)?,"close":close});
    assert_eq!(fixture()?.get("background"), Some(&report));
    Ok(())
}

struct Held {
    entered: Arc<tokio::sync::Notify>,
    released: Arc<tokio::sync::Notify>,
    attempts: AtomicUsize,
}

impl ObservationExporter for Held {
    async fn export(&self, batch: &ObservationDeliveryBatch) -> Result<ExportAck, DeliveryError> {
        if self.attempts.fetch_add(1, Ordering::Relaxed) == 0 {
            self.entered.notify_one();
            self.released.notified().await;
        }
        Ok(batch.acknowledge())
    }
}

#[tokio::test]
async fn automatic_delivery_yields_to_a_waiting_flush_and_stops_on_last_drop() -> Test {
    for release in [false, true] {
        let entered = Arc::new(tokio::sync::Notify::new());
        let released = Arc::new(tokio::sync::Notify::new());
        let mut options = BusOptions::default();
        options.max_batch_events = Some(1);
        let bus = ObservationBus::new(
            options,
            Held {
                entered: entered.clone(),
                released: released.clone(),
                attempts: AtomicUsize::new(0),
            },
        )?;
        let logger = bus.logger();
        bus.capture(&event(1, "critical")?)?;
        bus.capture(&event(2, "critical")?)?;
        timeout(Duration::from_secs(3), entered.notified()).await?;
        if release {
            let (report, ()) = tokio::join!(biased;bus.flush(),async{released.notify_one()});
            let result = report?;
            assert_eq!(result.exported_events, 1);
            assert!(result.complete);
            assert_eq!(bus.health()?.exported, 2);
        }
        drop(bus);
        assert_eq!(Arc::strong_count(&entered), 2);
        drop(logger);
        timeout(Duration::from_secs(3), released_worker(&entered)).await?;
    }
    Ok(())
}

async fn released_worker(entered: &Arc<tokio::sync::Notify>) {
    while Arc::strong_count(entered) != 1 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn exporter_retries_once_across_pause_expiry_without_another_capture() -> Test {
    let calls = Calls::default();
    let mut options = BusOptions::default();
    options.max_batch_events = Some(1);
    let sink = Recorder::register("automatic", &calls, false);
    let bus = ObservationBus::from_exporters(options, DeliveryMode::Operational, vec![sink])?;
    bus.capture(&event(1, "normal")?)?;
    tokio::task::yield_now().await;
    assert_eq!(history(&calls)?.len(), 1);
    tokio::time::advance(Duration::from_micros(249_950)).await;
    tokio::task::yield_now().await;
    assert_eq!(history(&calls)?.len(), 1);
    tokio::time::advance(Duration::from_micros(150)).await;
    tokio::time::advance(Duration::from_millis(3)).await;
    tokio::task::yield_now().await;
    assert_eq!(bus.health()?.exported, 1);
    tokio::time::advance(Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    assert_eq!(history(&calls)?.len(), 2);
    bus.shutdown().await?;
    Ok(())
}
