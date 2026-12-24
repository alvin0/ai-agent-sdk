use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFailure {
    pub(in crate::run_engine) message: String,
    pub(in crate::run_engine) code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider_retry_after_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    request_id: Option<String>,
}

impl ModelFailure {
    pub(in crate::run_engine) const OVER_LEDGER: &str = "LEDGER_LIMIT_EXCEEDED";

    pub(in crate::run_engine) fn aborted(message: String) -> Self {
        Self::local("ABORTED", message)
    }

    pub(in crate::run_engine) fn summary_failure(message: &str) -> Self {
        Self::local("COMPACTION_FAILED", message.to_owned())
    }

    pub(in crate::run_engine) fn checkpoint_failed(message: String) -> Self {
        Self::local("CHECKPOINT_FAILED", format!("history checkpoint failed: {message}"))
    }

    pub(in crate::run_engine) fn step_rejected(message: String) -> Self {
        Self::local("STEP_REJECTED", message)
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
        Self::local(
            "INVALID_MODEL_STREAM",
            "model adapter emitted data after its terminal finish chunk".into(),
        )
    }

    pub(in crate::run_engine) fn invalid_chunk(kind: &str) -> Self {
        Self::local(
            "INVALID_MODEL_STREAM",
            format!("model adapter emitted an invalid stream chunk: {kind}"),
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
        let mut fields = serde_json::Map::from_iter([
            ("type".into(), "ModelError".into()),
            ("message".into(), self.message.clone().into()),
            ("code".into(), self.code.clone().into()),
        ]);
        if let Some(status) = self.status {
            fields.insert("status".into(), status.into());
        }
        fields.into()
    }

    /// What a report tells about the failure that ended its run.
    pub(in crate::run_engine) fn diagnostic(&self) -> serde_json::Value {
        let mut fields = serde_json::Map::from_iter([("code".into(), self.code.clone().into())]);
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
        }
    }
}
