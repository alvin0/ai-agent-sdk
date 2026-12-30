//! OpenTelemetry span operations. The application owns the tracer and its context storage.
use super::otel;
use crate::observability::delivery::DeliveryError;
use serde::Serialize;
use serde_json::{Map, Value, json};

/// A tracer-issued context.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpanContext {
    /// 32 lowercase hexadecimal characters.
    pub trace_id: String,
    /// 16 lowercase hexadecimal characters.
    pub span_id: String,
    /// W3C trace flags.
    pub trace_flags: u8,
}

impl SpanContext {
    /// Use identities and sampling flags supplied by the tracer.
    pub fn new(trace_id: impl Into<String>, span_id: impl Into<String>, trace_flags: u8) -> Self {
        Self {
            trace_id: trace_id.into(),
            span_id: span_id.into(),
            trace_flags,
        }
    }
}

/// Facts passed to an application tracer before entering a span.
#[non_exhaustive]
pub struct SpanStart {
    /// OpenTelemetry operation name.
    pub name: String,
    /// Parent context, absent for a root.
    pub parent: Option<SpanContext>,
    /// UTC start time.
    pub started_at: String,
    /// Initial semantic attributes.
    pub attributes: Map<String, Value>,
    /// The OpenTelemetry span kind.
    pub kind: SpanKind,
}

/// Span kinds emitted for SDK operations.
pub enum SpanKind {
    /// Local work.
    Internal,
    /// An outbound call.
    Client,
}

impl SpanKind {
    /// Numeric value used by the OpenTelemetry API.
    pub fn code(&self) -> u8 {
        match self {
            Self::Internal => 0,
            Self::Client => 2,
        }
    }
}

/// OpenTelemetry status update before completion.
#[derive(Serialize)]
pub struct SpanStatus {
    /// Numeric OpenTelemetry status code.
    pub code: u8,
    /// Optional status description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Application bridge to an OpenTelemetry implementation.
pub trait Tracer {
    /// Start the operation and return the assigned identities.
    fn start_span(&self, request: &SpanStart) -> Result<SpanContext, DeliveryError>;
    /// Apply the terminal status.
    fn set_status(&self, span: &SpanContext, status: &SpanStatus) -> Result<(), DeliveryError>;
    /// Release the span at the supplied UTC instant.
    fn end(&self, span: &SpanContext, at: &str) -> Result<(), DeliveryError>;
}

/// Maps SDK operations onto tracer-owned spans.
pub struct OpenTelemetryBridge<T>(T);

/// A span with a stable traceparent. Repeated completions are ignored.
pub struct OpenSpan<'a, T> {
    tracer: &'a T,
    context: SpanContext,
    parent: String,
    ended: bool,
}

fn policy(name: &str, input: &Value) -> Result<Value, DeliveryError> {
    otel::dispatch(name, input, &mut |_, _| Ok(Value::Null)).map_err(|e| DeliveryError::new(e.message))
}

impl<T: Tracer> OpenTelemetryBridge<T> {
    /// Use the supplied tracer. No global registration is performed.
    pub fn new(tracer: T) -> Self {
        Self(tracer)
    }

    /// Map an SDK operation, UTC start and optional parent to a span.
    pub fn open_span(
        &self,
        (name, run_id): (&str, &str),
        at: &str,
        parent: Option<&SpanContext>,
    ) -> Result<OpenSpan<'_, T>, DeliveryError> {
        let initial = policy("otel.initial", &json!({"name":name,"runId":run_id}))?;
        let kind = otel::kind(name);
        let request = SpanStart {
            name: initial.get("name").and_then(Value::as_str).unwrap_or(name).to_owned(),
            attributes: initial
                .get("attributes")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default(),
            kind,
            parent: parent.cloned(),
            started_at: at.to_owned(),
        };
        let context = self.0.start_span(&request)?;
        let parent = serde_json::from_value(policy("otel.traceparent", &json!(context))?)?;
        Ok(OpenSpan {
            tracer: &self.0,
            context,
            parent,
            ended: false,
        })
    }
}

impl<T: Tracer> OpenSpan<'_, T> {
    /// Context for child spans.
    pub fn context(&self) -> &SpanContext {
        &self.context
    }
    /// Value of the W3C traceparent header.
    pub fn traceparent(&self) -> &str {
        &self.parent
    }
    /// Set status and end exactly once, even if the status callback fails.
    pub fn end(&mut self, success: bool, at: &str) -> Result<(), DeliveryError> {
        if self.ended {
            return Ok(());
        }
        self.ended = true;
        let status = SpanStatus {
            code: otel::completion_code(success),
            message: (!success).then(|| "error".to_owned()),
        };
        let updated = self.tracer.set_status(&self.context, &status);
        updated.and(self.tracer.end(&self.context, at))
    }
}
