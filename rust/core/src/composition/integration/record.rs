//! Operation evidence is a versioned log schema. The logger validates borrowed fields without copying them.
use crate::composition::{observation_counter, string_is_bounded};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;
use std::{fmt, time::Duration};

/// An operation or attempt could not be represented by version 1 of the integration log schema.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidIntegrationEvidence;

impl fmt::Display for InvalidIntegrationEvidence {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Invalid integration evidence")
    }
}

impl std::error::Error for InvalidIntegrationEvidence {}

/// Terminal outcome. A terminal event requires an explicit outcome.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum IntegrationStatus {
    /// The integration finished successfully.
    Success,
    /// The integration reported a failure.
    Error,
    /// Cancellation interrupted the operation.
    Aborted,
    /// Admission was refused.
    Rejected,
    /// No outcome is available.
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Attempt {
    attempt_id: String,
    attempt_number: u64,
}

/// Correlation data for an integration operation. By default the record describes the whole operation.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationOperation {
    integration_family: String,
    integration_operation: String,
    operation_id: String,
    #[serde(flatten)]
    attempt: Option<Attempt>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    LogicalStart,
    AttemptStart,
    LogicalTerminal,
    AttemptTerminal,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Outcome {
    status: IntegrationStatus,
    #[serde(serialize_with = "duration")]
    duration_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_code: Option<String>,
}

fn duration<S: Serializer>(ms: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    if crate::accounting::is_safe_integer(*ms) {
        serializer.serialize_u64(observation_counter(*ms, 0.))
    } else {
        serializer.serialize_f64(*ms)
    }
}

/// A validated record suitable for the structured fields of a log. Uses schema version 1.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", try_from = "Value")]
pub struct OperationEvidence {
    integration_schema_version: u8,
    #[serde(flatten)]
    operation: IntegrationOperation,
    kind: Kind,
    #[serde(flatten)]
    outcome: Option<Outcome>,
}

impl IntegrationOperation {
    /// Start correlating a logical operation. Names allow up to 64 UTF-8 bytes each and IDs up to 128.
    /// Validation occurs when constructing the start or terminal record.
    pub fn new(family: impl Into<String>, name: impl Into<String>, id: impl Into<String>) -> Self {
        Self {
            integration_family: family.into(),
            integration_operation: name.into(),
            operation_id: id.into(),
            attempt: None,
        }
    }

    /// Identify one physical attempt. Numbers begin at one and must fit a JavaScript safe integer.
    #[must_use]
    pub fn attempt(&self, id: impl Into<String>, number: u64) -> Self {
        Self {
            attempt: Some(Attempt {
                attempt_id: id.into(),
                attempt_number: number,
            }),
            ..self.clone()
        }
    }

    /// Validate and produce the start record, without duration or outcome.
    pub fn start(&self) -> Result<OperationEvidence, InvalidIntegrationEvidence> {
        self.record(None)
    }

    /// Validate and produce the terminal record. An optional error code has a 128-byte limit.
    pub fn terminal(
        &self,
        status: IntegrationStatus,
        elapsed: Duration,
        code: Option<&str>,
    ) -> Result<OperationEvidence, InvalidIntegrationEvidence> {
        self.record(Some((status, elapsed.as_secs_f64() * 1000., code)))
    }

    fn record(&self, end: Option<Conclusion<'_>>) -> Result<OperationEvidence, InvalidIntegrationEvidence> {
        let facts = Facts {
            family: &self.integration_family,
            name: &self.integration_operation,
            id: &self.operation_id,
            attempt: self.attempt.as_ref().map(|a| {
                (
                    a.attempt_id.as_str(),
                    serde_json::Number::from(a.attempt_number).as_f64().unwrap_or_default(),
                )
            }),
            end,
        };
        facts.check(native_text)?;
        Ok(facts.into_record())
    }
}

fn native_text(text: &str, limit: usize) -> bool {
    if text.len() > limit {
        return false;
    }
    if text.contains(crate::js_json_utf16::MARKER) {
        return string_is_bounded(&crate::js_json_utf16::protect_marker(text), limit);
    }
    string_is_bounded(text, limit)
}

type Conclusion<'a> = (IntegrationStatus, f64, Option<&'a str>);

pub(super) struct Facts<'a> {
    family: &'a str,
    name: &'a str,
    id: &'a str,
    attempt: Option<(&'a str, f64)>,
    end: Option<Conclusion<'a>>,
}

impl<'a> Facts<'a> {
    pub(super) fn read(data: &'a Value, valid: fn(&str, usize) -> bool) -> Result<Self, InvalidIntegrationEvidence> {
        let text = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or_default();
        let number = |key: &str| data.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
        if number("integrationSchemaVersion") != 1.0 {
            return Err(InvalidIntegrationEvidence);
        }
        let label = |key: &str| {
            data.get(key)
                .filter(|v| v.is_string())
                .ok_or(InvalidIntegrationEvidence)
        };
        let kind = Kind::deserialize(label("kind")?).map_err(|_| InvalidIntegrationEvidence)?;
        let attempt = matches!(kind, Kind::AttemptStart | Kind::AttemptTerminal)
            .then(|| (text("attemptId"), number("attemptNumber")));
        let end = if matches!(kind, Kind::LogicalTerminal | Kind::AttemptTerminal) {
            let status = IntegrationStatus::deserialize(label("status")?).map_err(|_| InvalidIntegrationEvidence)?;
            Some((
                status,
                number("durationMs"),
                data.get("errorCode").map(|_| text("errorCode")),
            ))
        } else {
            None
        };
        let facts = Self {
            family: text("integrationFamily"),
            name: text("integrationOperation"),
            id: text("operationId"),
            attempt,
            end,
        };
        facts.check(valid)?;
        Ok(facts)
    }

    fn check(&self, valid: fn(&str, usize) -> bool) -> Result<(), InvalidIntegrationEvidence> {
        let bounded = |text: &str, limit| valid(text, limit).then_some(()).ok_or(InvalidIntegrationEvidence);
        bounded(self.family, 64)?;
        bounded(self.name, 64)?;
        bounded(self.id, 128)?;
        if let Some((id, number)) = self.attempt {
            bounded(id, 128)?;
            if number < 1.0 || !crate::accounting::is_safe_integer(number) {
                return Err(InvalidIntegrationEvidence);
            }
        }
        if let Some((_, ms, code)) = self.end {
            if !ms.is_finite() || ms < 0. {
                return Err(InvalidIntegrationEvidence);
            }
            if let Some(text) = code {
                bounded(text, 128)?;
            }
        }
        Ok(())
    }

    fn into_record(self) -> OperationEvidence {
        let kind = match (self.attempt.is_some(), self.end.is_some()) {
            (false, false) => Kind::LogicalStart,
            (true, false) => Kind::AttemptStart,
            (false, true) => Kind::LogicalTerminal,
            (true, true) => Kind::AttemptTerminal,
        };
        let mut operation = IntegrationOperation::new(self.family, self.name, self.id);
        operation.attempt = self.attempt.map(|(id, n)| Attempt {
            attempt_id: id.into(),
            attempt_number: observation_counter(n, 0.),
        });
        let outcome = self.end.map(|(status, duration_ms, code)| Outcome {
            status,
            duration_ms,
            error_code: code.map(str::to_owned),
        });
        OperationEvidence {
            integration_schema_version: 1,
            operation,
            kind,
            outcome,
        }
    }
}

impl TryFrom<Value> for OperationEvidence {
    type Error = InvalidIntegrationEvidence;
    fn try_from(value: Value) -> Result<Self, Self::Error> {
        Ok(Facts::read(&value, native_text)?.into_record())
    }
}

impl OperationEvidence {
    /// Family, operation name and logical ID in that order.
    pub fn identity(&self) -> (&str, &str, &str) {
        let op = &self.operation;
        (&op.integration_family, &op.integration_operation, &op.operation_id)
    }

    /// Attempt ID and one-based number, absent on logical events.
    pub fn attempt(&self) -> Option<(&str, u64)> {
        self.operation
            .attempt
            .as_ref()
            .map(|a| (a.attempt_id.as_str(), a.attempt_number))
    }

    /// Terminal status, elapsed milliseconds and optional error code. Absent on start records.
    pub fn outcome(&self) -> Option<(IntegrationStatus, f64, Option<&str>)> {
        self.outcome
            .as_ref()
            .map(|o| (o.status, o.duration_ms, o.error_code.as_deref()))
    }
}

pub(crate) enum IntegrationLog {
    Logical,
    Attempt,
    End(IntegrationStatus),
}

impl IntegrationLog {
    pub(crate) fn terminal(status: Option<&str>) -> Self {
        Self::End(match status {
            Some("error") => IntegrationStatus::Error,
            Some("success") => IntegrationStatus::Success,
            _ => IntegrationStatus::Aborted,
        })
    }

    pub(crate) const fn description(&self) -> (&'static str, &'static str) {
        match self {
            Self::Logical => ("info", "SDK integration operation started"),
            Self::Attempt => ("info", "SDK integration attempt started"),
            Self::End(IntegrationStatus::Success) => ("info", "SDK integration operation completed"),
            Self::End(IntegrationStatus::Error) => ("error", "SDK integration operation failed"),
            Self::End(_) => ("info", "SDK integration operation aborted"),
        }
    }
}

impl OperationEvidence {
    /// Severity and text used by the SDK integration logger for this record.
    pub fn log_entry(&self) -> (crate::observability::pipeline::sdk::LogLevel, &'static str) {
        use crate::observability::pipeline::sdk::LogLevel;
        let event = match self.outcome() {
            Some((status, _, _)) => IntegrationLog::End(status),
            None if self.attempt().is_some() => IntegrationLog::Attempt,
            None => IntegrationLog::Logical,
        };
        let (level, text) = event.description();
        (
            if level == "error" {
                LogLevel::Error
            } else {
                LogLevel::Info
            },
            text,
        )
    }
}
