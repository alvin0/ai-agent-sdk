//! Evaluate named TypeSafe questions using the same plan and transport as the binding.
use super::{
    Outcome, TextMode, get,
    hooks::{Evidence, Hooks, Native},
    input,
    providers::{self, Provider},
    put, transport,
    types::{Attempt, Decision, Evaluation, Failure},
};
use crate::io::{AbortSignal, Host};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::BTreeMap};

/// TypeSafe connection settings. The provider does not load credentials from the environment.
#[derive(Default)]
pub struct TypesafeOptions {
    /// Root of the API. Defaults to <https://api.typesafe.ai/v1>.
    pub base_url: Option<String>,
    /// Permit HTTP, disabled by default even on loopback.
    pub allow_insecure_http: bool,
    /// Additional endpoint headers. Transport headers are reserved.
    pub headers: BTreeMap<String, String>,
    /// Per-request deadline, in milliseconds. Defaults to 2147483647.
    pub request_timeout_ms: Option<u32>,
    /// Request limit. Defaults to two MiB.
    pub max_request_bytes: Option<u32>,
    /// Response limit. Defaults to four MiB.
    pub max_response_bytes: Option<u32>,
}

/// Portable validated settings without credential material.
pub struct Deployment {
    config: Value,
    headers: Value,
    origin: String,
}

pub(super) fn failure(value: Value) -> Failure {
    let mut error = Failure::invalid(
        value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Decision failed"),
    );
    if let Some(code) = value.get("code").and_then(Value::as_str) {
        error.code = code.into();
    }
    error.status = value
        .get("status")
        .and_then(Value::as_u64)
        .and_then(|n| u16::try_from(n).ok());
    error.request_id = value.get("requestId").and_then(Value::as_str).map(str::to_owned);
    error.provider_retry_after_ms = value
        .get("providerRetryAfterMs")
        .and_then(Value::as_f64)
        .and_then(|v| v.ceil().to_string().parse().ok());
    error
}

/// Check the URL facts only after the caller has provided the endpoint.
pub fn valid_root(scheme: &str, disallowed: bool, http: bool) -> bool {
    !disallowed && (scheme == "https:" || scheme == "http:" && http)
}

/// Default TypeSafe deployment.
pub const TYPESAFE_ROOT: &str = "https://api.typesafe.ai/v1";

impl Deployment {
    /// Validate the origin and transport configuration without touching a credential.
    pub fn typesafe(options: TypesafeOptions) -> Result<Self, Failure> {
        let raw = options.base_url.as_deref().unwrap_or(TYPESAFE_ROOT);
        let url = url::Url::parse(raw).map_err(|_| Failure::invalid("Invalid URL"))?;
        let disallowed = !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some_and(|q| !q.is_empty())
            || url.fragment().is_some_and(|f| !f.is_empty());
        let valid = valid_root(&format!("{}:", url.scheme()), disallowed, options.allow_insecure_http);
        let facts = json!({"url":url.as_str(),"validUrl":valid,"requestTimeoutMs":options.request_timeout_ms,
            "maxRequestBytes":options.max_request_bytes,"maxResponseBytes":options.max_response_bytes});
        let config = providers::config(Provider::Typesafe, &facts, TextMode::Unicode).map_err(failure)?;
        let entries = options.headers.into_iter().collect::<Vec<_>>();
        let headers = providers::headers(Provider::Typesafe, &json!({"headers":entries})).map_err(failure)?;
        Ok(Self {
            config,
            headers,
            origin: url.origin().ascii_serialization(),
        })
    }

    fn plan(&self, decision: &Decision) -> Outcome {
        let mut facts = json!(decision);
        let provider = Provider::Typesafe;
        put(&mut facts, "provider", json!("typesafe"));
        providers::target(provider, &facts, TextMode::Unicode)?;
        if let (Some(facts), Some(config)) = (facts.as_object_mut(), self.config.as_object()) {
            facts.extend(config.clone());
        }
        input::validate(&facts, TextMode::Unicode)?;
        let mut packet = providers::plan(provider, &facts, TextMode::Unicode)?;
        for key in ["model", "provider", "baseUrl", "questions"] {
            put(&mut packet, key, get(&facts, key).clone());
        }
        put(&mut packet, "kind", json!("typesafe"));
        put(&mut packet, "label", json!(provider.label()));
        put(&mut packet, "headers", self.headers.clone());
        put(
            &mut packet,
            "attribution",
            json!({"user-agent":crate::leaf::user_agent()}),
        );
        put(&mut packet, "maxResponse", get(&facts, "maxResponseBytes").clone());
        Ok(packet)
    }

    /// Perform one physical attempt. The result retains usage on decode failures.
    pub async fn evaluate(&self, host: &impl Host, token: &str, decision: Decision) -> Evaluation {
        let report = RefCell::new(Evidence::default());
        let hooks = Hooks::Application(Native {
            origin: &self.origin,
            traceparent: decision.traceparent.as_deref(),
            token,
            evidence: &report,
        });
        let run = async {
            let plan = self.plan(&decision).map_err(failure)?;
            let answer = transport::dispatch(host, &plan, &AbortSignal::default(), (TextMode::Unicode, hooks))
                .await
                .map_err(failure)?;
            serde_json::from_value(get(&answer, "value").clone())
                .map_err(|_| Failure::transport("Invalid validated answer"))
        };
        let result = run.await;
        let Evidence { start, end } = report.into_inner();
        let attempt = serde_json::from_value(start)
            .ok()
            .zip(serde_json::from_value(end).ok())
            .map(|(start, end)| Attempt { start, end });
        Evaluation { result, attempt }
    }
}
