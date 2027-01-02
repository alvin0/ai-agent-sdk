use serde::{Deserialize, Serialize};

/// A terminal failure reported by a model. Status, retry delay and request id are optional.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFailure {
    /// Provider diagnostic.
    pub message: String,
    /// Model error code.
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// HTTP status, absent by default.
    pub status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider_retry_after_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// Provider request id, absent by default.
    pub request_id: Option<String>,
    /// What else the adapter told about its failure. Readers of the outcome see it.
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

const AFTER_FINISH: &str = "model adapter emitted data after its terminal finish chunk";

impl ModelFailure {
    pub(in crate::run_engine) const OVER_LEDGER: &str = "LEDGER_LIMIT_EXCEEDED";
    /// A lifecycle hook of the application asked the run to stop.
    pub(in crate::run_engine) const HOOK_STOP: &str = "LIFECYCLE_HOOK_STOP";
    /// The application refused a change of model during admission.
    pub(in crate::run_engine) const SWITCH_DENIED: &str = "LIFECYCLE_MODEL_SWITCH_DENIED";
    /// The model called a tool in a request that has none.
    pub(in crate::run_engine) const DISABLED_CALL: &str = "INVALID_TOOL_CALL";
    /// A worker did not get the results of its dependencies, so it never started.
    pub(in crate::run_engine) const HANDOFF: &str = "TEAM_DEPENDENCY_HANDOFF_FAILED";

    pub(in crate::run_engine) fn aborted(message: String) -> Self {
        Self::local("ABORTED", message)
    }

    pub(in crate::run_engine) fn summary_failure(message: &str) -> Self {
        Self::local("COMPACTION_FAILED", message.to_owned())
    }

    /// A summary that broke a rule for streams names the summary and not the reply of the run.
    pub(in crate::run_engine) fn of_summary(self) -> Self {
        let message = if self.code == "MODEL_RESPONSE_TOO_LARGE" {
            "compaction summary response exceeded its resource limit"
        } else if self.message == AFTER_FINISH {
            "compaction summarizer emitted data after its terminal finish chunk"
        } else {
            return self;
        };
        Self {
            message: message.into(),
            ..self
        }
    }

    pub(in crate::run_engine) fn checkpoint_failed(message: String) -> Self {
        Self::local("CHECKPOINT_FAILED", format!("history checkpoint failed: {message}"))
    }

    pub(in crate::run_engine) fn step_rejected(message: String) -> Self {
        Self::local("STEP_REJECTED", message)
    }

    /// The provider named no tool, or gave the call no id.
    pub(in crate::run_engine) fn unusable_call() -> Self {
        Self::local(
            Self::DISABLED_CALL,
            "provider emitted a host tool call with invalid identity, name, or arguments".into(),
        )
    }

    pub(in crate::run_engine) fn invalid_continuation() -> Self {
        Self::local(
            "INVALID_TURN_CONTINUATION",
            crate::agent_loop::run_errors::INVALID_CONTINUATION.into(),
        )
    }

    /// The host sent a reply that the engine cannot read.
    pub(in crate::run_engine) fn invalid_reply(message: String) -> Self {
        Self::local("INVALID_HOST_REPLY", message)
    }

    /// The value that started the run is no user message.
    pub(in crate::run_engine) fn refused_input(message: String) -> Self {
        Self::local("INVALID_RUN_INPUT", message)
    }

    /// A caller sees it as a plain error, without a code.
    pub(in crate::run_engine) fn is_thrown(&self) -> bool {
        matches!(
            &*self.code,
            "INVALID_TURN_CONTINUATION" | "INVALID_HOST_REPLY" | "INVALID_RUN_INPUT"
        )
    }

    /// The run needs more than a cap of its ledger allows.
    pub(in crate::run_engine) fn over_ledger(message: String) -> Self {
        Self::local(Self::OVER_LEDGER, message)
    }

    pub(in crate::run_engine) fn response_limit(dimension: String) -> Self {
        Self::local(
            "MODEL_RESPONSE_TOO_LARGE",
            format!("model response exceeds the {dimension} limit"),
        )
    }

    pub(in crate::run_engine) fn after_finish() -> Self {
        Self::local("INVALID_MODEL_STREAM", AFTER_FINISH.into())
    }

    pub(in crate::run_engine) fn invalid_chunk(kind: &str) -> Self {
        Self::local(
            "INVALID_MODEL_STREAM",
            format!("model adapter emitted an invalid stream chunk: {kind}"),
        )
    }

    pub(in crate::run_engine) fn unfinished_block(kind: &str) -> Self {
        Self::local(
            "INVALID_MODEL_STREAM",
            format!(
                "model adapter emitted an invalid block sequence: cannot assemble incomplete block of type \"{kind}\""
            ),
        )
    }

    pub(in crate::run_engine) fn stream_abort_message(&self) -> &str {
        match self.code.as_str() {
            "MODEL_RESPONSE_TOO_LARGE" => "model response resource limit exceeded",
            "INVALID_MODEL_STREAM" => "invalid model stream",
            _ => &self.message,
        }
    }

    pub(in crate::run_engine) fn span_error(&self) -> serde_json::Value {
        serde_json::json!({ "type": "ModelError", "message": self.message, "code": self.code })
    }

    /// The failure as an observed operation tells it. It is a plain object, no error.
    pub(in crate::run_engine) fn observed(&self) -> serde_json::Value {
        let own = |key| self.extra.get(key).cloned().unwrap_or_default();
        let name = Some(own("type")).filter(serde_json::Value::is_string);
        crate::observation::error::record(&serde_json::json!({
            "kind": "record",
            "name": name.unwrap_or_else(|| own("name")),
            "message": self.message,
            "code": self.code,
            "retryable": own("retryable"),
            "status": self.status,
        }))
    }

    /// What a report tells about the failure that ended its run.
    pub(in crate::run_engine) fn diagnostic(&self) -> serde_json::Value {
        let mut fields = serde_json::Map::from_iter([("code".into(), self.code.clone().into())]);
        if let Some(retryable) = self.extra.get("retryable").filter(|value| value.is_boolean()) {
            fields.insert("retryable".into(), retryable.clone());
        }
        if let Some(status) = self.status {
            fields.insert("status".into(), status.into());
        }
        fields.into()
    }

    pub(in crate::run_engine) fn report_error(
        &self,
        policy: &super::super::report::transport::Retry,
    ) -> serde_json::Value {
        let retryable = policy.covers(&self.code);
        let mut fields = serde_json::Map::from_iter([
            ("type".into(), "Error".into()),
            ("message".into(), "Agent operation failed".into()),
            ("code".into(), self.code.clone().into()),
            ("retryable".into(), retryable.into()),
        ]);
        if let Some(status) = self.status {
            fields.insert("status".into(), status.into());
        }
        fields.into()
    }

    pub(in crate::run_engine) fn local(code: &str, message: String) -> Self {
        Self {
            message,
            code: code.into(),
            status: None,
            provider_retry_after_ms: None,
            request_id: None,
            extra: serde_json::Map::new(),
        }
    }
}

impl From<ModelFailure> for crate::run_engine::agent::Error {
    fn from(failure: ModelFailure) -> Self {
        failure.to_error()
    }
}

impl ModelFailure {
    /// Construct a failure without transport details.
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::local(&code.into(), message.into())
    }
    /// Suggested retry delay. Absent for an unreported or invalid value.
    pub fn provider_retry_after(&self) -> Option<std::time::Duration> {
        self.provider_retry_after_ms
            .and_then(|ms| std::time::Duration::try_from_secs_f64(ms / 1000.0).ok())
    }
    /// Set a server-supplied retry delay. Does not make this failure retryable.
    pub fn with_retry_after(mut self, delay: std::time::Duration) -> Self {
        self.provider_retry_after_ms = Some(delay.as_secs_f64() * 1000.0);
        self
    }

    pub(in crate::run_engine) fn to_error(&self) -> crate::run_engine::agent::Error {
        use crate::run_engine::agent::Error;
        Error::Model {
            code: self.code.clone(),
            message: self.message.clone(),
            status: self.status,
            retry_after: self.provider_retry_after(),
            retryable: self
                .extra
                .get("retryable")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or_default(),
        }
    }
}
