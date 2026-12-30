//! Compare queue admission, privacy, delivery, logging and trace effects to 0.1.19.
use ai_agent_sdk::observability::{
    BusOptions, ContentPolicy, DeliveryError, ExportAck, LogLevel, MemoryObservationExporter, ObservationBus,
    ObservationDeliveryBatch, ObservationEvent, ObservationExporter, OpenTelemetryBridge, SpanContext, SpanStart,
    SpanStatus, Tracer,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering},
};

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

fn project(memory: &MemoryObservationExporter) -> Test<Vec<Value>> {
    Ok(memory
        .events()?
        .into_iter()
        .map(|e| json!({"name":e.name,"data":e.data,"priority":e.priority}))
        .collect())
}

fn fixture() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("observation_bus.json"))?)
}

#[tokio::test]
async fn eviction_redaction_and_drain_match_typescript() -> Test {
    let memory = MemoryObservationExporter::default();
    let mut options = BusOptions::default();
    options.max_queue_events = Some(2);
    options.max_queue_bytes = Some(1_000_000);
    options.content = ContentPolicy::Metadata;
    let bus = ObservationBus::new(options, memory.clone())?;
    let mut statuses = Vec::new();
    for (n, priority) in (1..).zip(["verbose", "normal", "critical", "critical", "critical"]) {
        statuses.push(bus.capture(&event(n, priority)?)?.status);
    }
    let health = bus.health()?;
    let flush = bus.flush().await?;
    bus.shutdown().await?;
    let closed = bus.capture(&event(6, "normal")?)?.status;
    let report = json!({"statuses":statuses,"droppedVerbose":health.dropped_verbose,
        "droppedNormal":health.dropped_normal,
        "criticalRejected":health.critical_rejected,"queuedEvents":health.queued_events,
        "complete":flush.complete,"exportedEvents":flush.exported_events,"pendingEvents":flush.pending_events,
        "closed":closed,"events":project(&memory)?});
    assert_eq!(fixture()?.get("queue"), Some(&report));
    Ok(())
}

#[tokio::test]
async fn nested_loggers_filter_and_redact() -> Test {
    let memory = MemoryObservationExporter::default();
    let mut options = BusOptions::default();
    options.minimum_log_level = LogLevel::Info;
    let bus = ObservationBus::new(options, memory.clone())?;
    let logger = bus.logger().field("subsystem", "provider");
    logger.log(LogLevel::Debug, "filtered")?;
    logger
        .clone()
        .field("operation", "catalog")
        .field("authorization", "fixture")
        .log(LogLevel::Info, "ready")?;
    logger.field("code", "CATALOG_FAILED").log(LogLevel::Error, "failed")?;
    bus.shutdown().await?;
    assert_eq!(fixture()?.get("logs"), Some(&json!(project(&memory)?)));
    Ok(())
}

#[derive(Default, Clone)]
struct Recorder {
    calls: Arc<Mutex<Vec<Value>>>,
    next: Arc<AtomicU32>,
}

impl Recorder {
    fn record(&self, value: Value) -> Result<(), DeliveryError> {
        self.calls
            .lock()
            .map_err(|_| DeliveryError::new("trace lock"))?
            .push(value);
        Ok(())
    }
}
impl Tracer for Recorder {
    fn start_span(&self, request: &SpanStart) -> Result<SpanContext, DeliveryError> {
        let index = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let parent = request.parent.as_ref().map(|p| p.span_id.clone());
        self.record(json!([
            "start",
            request.name,
            parent.is_none(),
            request.started_at,
            parent
        ]))?;
        Ok(SpanContext::new("a".repeat(32), format!("{index:016}"), 1))
    }
    fn set_status(&self, span: &SpanContext, status: &SpanStatus) -> Result<(), DeliveryError> {
        let index = span.span_id.parse::<u32>().map_err(|_| DeliveryError::new("index"))?;
        self.record(json!(["status", index, status]))
    }
    fn end(&self, span: &SpanContext, at: &str) -> Result<(), DeliveryError> {
        let index = span.span_id.parse::<u32>().map_err(|_| DeliveryError::new("index"))?;
        self.record(json!(["end", index, at]))
    }
}

#[test]
fn root_and_child_spans_match_typescript() -> Test {
    let trace = Recorder::default();
    let bridge = OpenTelemetryBridge::new(trace.clone());
    let mut root = bridge.open_span(("sdk.agent.run", "run"), AT, None)?;
    let mut child = bridge.open_span(("sdk.model.call", "run"), AT, Some(root.context()))?;
    child.end(false, AT)?;
    child.end(true, AT)?;
    root.end(true, AT)?;
    let calls = trace.calls.lock().map_err(|_| "trace")?.clone();
    let report = json!({"calls":calls,"parents":[root.traceparent(),child.traceparent()]});
    assert_eq!(fixture()?.get("spans"), Some(&report));
    Ok(())
}

struct WrongAck;
impl ObservationExporter for WrongAck {
    async fn export(&self, batch: &ObservationDeliveryBatch) -> Result<ExportAck, DeliveryError> {
        let mut ack = batch.acknowledge();
        ack.batch_id.push('x');
        Ok(ack)
    }
}

#[tokio::test]
async fn wrong_batch_id_does_not_consume_a_queued_event() -> Test {
    let bus = ObservationBus::new(BusOptions::default(), WrongAck)?;
    bus.capture(&event(1, "critical")?)?;
    assert!(!bus.flush().await?.complete);
    assert_eq!(bus.health()?.queued_events, 1);
    assert_eq!(bus.health()?.exported, 0);
    Ok(())
}
