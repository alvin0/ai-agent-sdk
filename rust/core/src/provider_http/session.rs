use crate::io::{AbortController, AbortSignal, Host, HostError, HttpRequest, HttpResponse};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Emission, PreparedBody, Request, decode, failure, logs, race};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Endpoint {
    pub(super) url: String,
    pub(super) origin: String,
    #[serde(default)]
    pub(super) log_url: Option<String>,
}

#[derive(Clone, Deserialize)]
pub(super) struct WireBody {
    pub(super) encoded: Option<String>,
    #[serde(rename = "retainedBytes")]
    retained_bytes: Option<usize>,
}

impl PreparedBody {
    /// Reuse the same encoded wire on every physical send.
    pub(super) fn encoded(encoded: String) -> Self {
        Self(std::rc::Rc::new(std::cell::RefCell::new(Some(WireBody {
            encoded: Some(encoded),
            retained_bytes: None,
        }))))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Evidence {
    pub(super) status: &'static str,
    dispatch_state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) http_status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) provider_request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) reported: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) usage_final: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Value>,
}

impl Evidence {
    pub(super) fn fail(&mut self, error: &Value) {
        if let Some(code) = error.get("code").and_then(Value::as_str) {
            self.status = if code == "ABORTED" { "aborted" } else { "error" };
            self.failure(error);
        }
    }

    pub(super) fn failure(&mut self, failure: &Value) {
        let mut record = json!({
            "type":"ModelError",
            "message":"provider attempt failed; inspect the stable code and request ID"
        });
        if let Some(code) = failure
            .get("code")
            .and_then(Value::as_str)
            .filter(|code| safe_code(code))
        {
            crate::provider_http::put(&mut record, "code", json!(code));
        }
        if let Some(status) = failure.get("status") {
            crate::provider_http::put(&mut record, "status", status.clone());
        }
        self.error = Some(record);
    }
}

fn safe_code(code: &str) -> bool {
    code.len() <= 128
        && code.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
        && code
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
}

pub(super) struct Session<'a, H> {
    pub(super) host: &'a H,
    pub(super) request: std::rc::Rc<Request>,
    pub(super) evidence: Evidence,
    pub(super) attempt_id: Option<String>,
    pub(super) log_id: String,
    pub(super) response_log: Option<logs::ResponseLog>,
    body: Option<PreparedBody>,
    admitted: bool,
    endpoint: Option<Endpoint>,
    pub(super) portable: bool,
    pub(super) schedule_reads: bool,
    pub(super) attempts: crate::run_engine::agent::AttemptLog,
}

impl<'a, H: Host> Session<'a, H> {
    pub(super) fn new(host: &'a H, request: impl Into<std::rc::Rc<Request>>, body: Option<PreparedBody>) -> Self {
        Self {
            host,
            request: request.into(),
            evidence: Evidence {
                status: "unknown",
                dispatch_state: "not-sent",
                http_status: None,
                provider_request_id: None,
                reported: None,
                usage_final: None,
                error: None,
            },
            attempt_id: None,
            log_id: String::new(),
            response_log: None,
            body,
            admitted: false,
            endpoint: None,
            portable: false,
            schedule_reads: false,
            attempts: Default::default(),
        }
    }

    /// Exchange streams can have an unacknowledged batch in addition to a pending read.
    pub(super) fn has_delivery(&self) -> bool {
        self.portable || self.schedule_reads
    }

    /// A shorter overall deadline subsumes the idle timer. Legacy transports
    /// guard their own delivery when they have a session timer.
    pub(super) fn attempt_bounds_idle(&self) -> bool {
        self.request
            .request_timeout_ms
            .is_some_and(|ms| !self.has_delivery() || ms <= self.request.limits.idle_timeout_ms)
    }

    pub(super) async fn race_idle<T>(&self, pull: impl Future<Output = T>, signal: &AbortSignal) -> Result<T, Value> {
        let ms = self.request.limits.idle_timeout_ms;
        super::race(pull, self.host.sleep(ms, signal)).await.map_err(|_| {
            failure::error(
                "TIMEOUT",
                format!("{} stream idle for more than {ms}ms", self.request.display_name),
            )
        })
    }

    /// Use the URL and origin of the prepared target when no endpoint callback is needed.
    pub(super) fn target(mut self, target: Option<&super::call::Target>) -> Self {
        self.portable = target.is_some();
        self.endpoint = target.map(|target| Endpoint {
            url: target.url.clone(),
            origin: target.origin.clone(),
            log_url: None,
        });
        self
    }

    pub(super) async fn run(
        mut self,
        parent: &AbortSignal,
        emit: impl AsyncFnMut(Emission, &AbortSignal) -> Result<(), HostError>,
    ) -> Result<Value, Value> {
        let request_timeout = self.request.request_timeout_ms;
        let controller = AbortController::child(parent);
        let signal = controller.signal();
        let host = self.host;
        let deadline = async {
            match request_timeout {
                Some(ms) => host.sleep(ms, &signal).await,
                None => std::future::pending().await,
            }
        };
        // An exchange can receive demand and an elapsed timer in one poll.
        // The deadline wins that tie. An enclosing cancellation wins both.
        let result = if self.has_delivery() {
            race(deadline, self.execute(&signal, emit)).await.err()
        } else {
            race(self.execute(&signal, emit), deadline).await.ok()
        };
        let result = match result {
            Some(result) => result,
            None => {
                let cause = json!({"name": "TimeoutError", "message": "The operation was aborted due to timeout"});
                controller.abort(cause.clone());
                let ms = request_timeout.unwrap_or_default();
                let mut error = failure::error(
                    "TIMEOUT",
                    format!("{} request exceeded its {ms}ms time limit", self.request.display_name),
                );
                crate::provider_http::put(&mut error, "cause", cause);
                Err(error)
            }
        };
        let result = match parent.reason() {
            Some(reason) if reason.get("consumerStopped") == Some(&Value::Bool(true)) => Ok(Value::Null),
            Some(reason) => Err(self.caller_failure(reason)),
            None => result,
        };
        self.settle(result).await
    }

    fn caller_failure(&self, reason: Value) -> Value {
        let mut error = failure::error(
            "ABORTED",
            format!("{} request aborted by caller", self.request.display_name),
        );
        crate::provider_http::put(&mut error, "cause", reason);
        error
    }

    async fn settle(mut self, mut result: Result<Value, Value>) -> Result<Value, Value> {
        let cleanup = AbortSignal::default();
        if let Some(log) = self.response_log.take() {
            let _ = self.host.call("responseLog", log.record(&self), &cleanup).await;
        }
        if self.admitted {
            if let Err(error) = &result {
                self.evidence.fail(error);
            }
            let _ = self.host.call("endAttempt", json!(self.evidence), &cleanup).await;
        }
        if self.evidence.dispatch_state != "not-sent" {
            self.attempts.finish(result.is_ok());
        }
        if self.evidence.dispatch_state != "not-sent"
            && let Err(error) = &mut result
        {
            // The caller then finds the error of the attempt inside the error of the request.
            crate::provider_http::put(error, "attempt", json!(true));
        }
        result
    }

    async fn execute(
        &mut self,
        signal: &AbortSignal,
        emit: impl AsyncFnMut(Emission, &AbortSignal) -> Result<(), HostError>,
    ) -> Result<Value, Value> {
        let (endpoint, body) = self.prepare(signal).await?;
        self.admit(&endpoint.origin, signal).await?;
        self.attempts.begin();
        self.evidence.dispatch_state = "unknown";
        let response = self.dispatch(&endpoint, body, signal).await?;
        if !(200..300).contains(&response.status) {
            return Err(failure::http_failure(self, &endpoint, response, signal).await);
        }
        if self.request.raw {
            decode::raw_response(self, endpoint, signal, emit).await?;
            drop(response);
            return Ok(Value::Null);
        }
        if self.request.json {
            return decode::json_response(self, endpoint, response, signal).await;
        }
        decode::stream(self, (&endpoint, response), signal, emit).await?;
        Ok(Value::Null)
    }

    async fn prepare(&mut self, signal: &AbortSignal) -> Result<(Endpoint, WireBody), Value> {
        let name = &self.request.display_name;
        let fallback = || format!("{name} stream failed");
        let body = self.wire_body(signal).await?;
        let bytes = body
            .encoded
            .as_ref()
            .map_or(body.retained_bytes.unwrap_or_default(), String::len);
        let max = self.request.max_request_bytes;
        if bytes > max {
            return Err(failure::error(
                "INVALID_REQUEST",
                format!("{name} request exceeds the {max}-byte limit"),
            ));
        }
        let endpoint = if let Some(endpoint) = self.endpoint.take() {
            endpoint
        } else {
            let endpoint = signal
                .race(self.host.call("endpoint", Value::Null, signal))
                .await
                .map_err(|error| failure::host_failure(error, fallback()))?;
            serde_json::from_value::<Endpoint>(endpoint)
                .map_err(|error| failure::error("INVALID_REQUEST", error.to_string()))?
        };
        self.log_id = logs::request_id(self.host);
        if let Some(ms) = self
            .request
            .request_logger_timeout_ms
            .filter(|_| self.request.log_request)
        {
            let record = logs::request(self, &endpoint, &body, bytes);
            let _ = race(
                self.host.call("requestLog", record, signal),
                self.host.sleep(ms, signal),
            )
            .await;
        }
        Ok((endpoint, body))
    }

    async fn wire_body(&self, signal: &AbortSignal) -> Result<WireBody, Value> {
        if let Some(body) = self.body.as_ref().and_then(|cache| cache.0.borrow().clone()) {
            return Ok(body);
        }
        let value = signal
            .race(self.host.call("body", Value::Null, signal))
            .await
            .map_err(|error| failure::host_failure(error, format!("{} stream failed", self.request.display_name)))?;
        let body: WireBody =
            serde_json::from_value(value).map_err(|error| failure::error("INVALID_REQUEST", error.to_string()))?;
        // A retained body lives on the prepared host. Each attempt must attach
        // that same string to its own fetch, so never cache just the length.
        if body.retained_bytes.is_none()
            && let Some(cache) = &self.body
        {
            *cache.0.borrow_mut() = Some(body.clone());
        }
        Ok(body)
    }

    async fn admit(&mut self, origin: &str, signal: &AbortSignal) -> Result<(), Value> {
        if let Some(reason) = signal.reason() {
            return Err(reason);
        }
        if !self.request.admission {
            return Ok(());
        }
        self.admitted = true;
        let result = signal.race(self.host.call(
            "startAttempt",
            json!({"provider": self.request.provider, "model": self.request.model, "method": "POST", "origin": origin}),
            signal,
        )).await;
        match result {
            Ok(value) => {
                self.attempt_id = value.get("attemptId").and_then(Value::as_str).map(str::to_owned);
                Ok(())
            }
            Err(HostError::Callback(cause) | HostError::Aborted(cause)) => Err(cause),
            Err(error) => Err(failure::host_failure(
                error,
                format!("{} stream failed", self.request.display_name),
            )),
        }
    }

    async fn dispatch(
        &mut self,
        endpoint: &Endpoint,
        body: WireBody,
        signal: &AbortSignal,
    ) -> Result<HttpResponse<H::Body>, Value> {
        let request = HttpRequest {
            method: "POST".into(),
            url: endpoint.url.clone(),
            headers: self.request.headers.clone(),
            body: body.encoded.map(String::into_bytes),
        };
        let response = signal.race(self.host.fetch(request, signal)).await.map_err(|error| {
            if let HostError::Redirect(status) = &error {
                self.evidence.http_status = *status;
                self.evidence.dispatch_state = "sent";
            }
            failure::host_failure(
                error,
                format!("{} request to {} failed", self.request.display_name, endpoint.origin),
            )
        })?;
        self.evidence.http_status = Some(response.status);
        self.evidence.dispatch_state = "sent";
        self.evidence.provider_request_id = failure::request_id(&response.headers).map(str::to_owned);
        if (300..400).contains(&response.status) {
            return Err(failure::host_failure(
                HostError::Redirect(Some(response.status)),
                String::new(),
            ));
        }
        Ok(response)
    }
}
