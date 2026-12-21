//! One credential-bound usage or image request under a shared deadline.
use super::{http, image, redirect, standalone};
use crate::{
    io::{AbortController, AbortSignal, ByteStream, Host, HttpRequest, HttpResponse},
    provider_http::{policy::Fault, put, race},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Endpoint {
    image: bool,
    url: String,
    timeout_ms: u64,
    max_bytes: u64,
    max_chunks: u64,
    body: Option<String>,
}

impl Endpoint {
    pub async fn run(self, host: &impl Host, parent: &AbortSignal) -> Result<Value, Value> {
        let controller = AbortController::child(parent);
        let signal = controller.signal();
        let timeout = http::fault("TimeoutError", "The operation was aborted due to timeout");
        match race(
            self.request(host, &signal),
            controller.timeout_after(host, self.timeout_ms, timeout.clone()),
        )
        .await
        {
            Ok(value) => value,
            Err(Ok(())) => Err(self.failure("timeout", None, Some(timeout))),
            Err(Err(error)) => Err(http::host_error_callback(error)),
        }
    }

    async fn request(&self, host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
        let headers = signal
            .race(host.call("auth", Value::Null, signal))
            .await
            .map_err(http::host_error_callback)?;
        let headers =
            serde_json::from_value(headers).map_err(|error| Fault::type_error(error.to_string()).task_value())?;
        let request = HttpRequest {
            method: if self.image { "POST" } else { "GET" }.into(),
            url: self.url.clone(),
            headers,
            body: self.body.as_ref().map(|body| body.as_bytes().to_vec()),
        };
        let response = signal.race(host.fetch(request, signal)).await.map_err(|error| {
            signal
                .reason()
                .unwrap_or_else(|| self.failure("network", None, Some(http::host_error_callback(error))))
        })?;
        let status = response.status;
        let mut facts = host.call("responseMeta", Value::Null, signal).await.map_err(|error| {
            signal
                .reason()
                .unwrap_or_else(|| self.failure("network", None, Some(http::host_error_callback(error))))
        })?;
        put(&mut facts, "status", json!(status));
        put(&mut facts, "url", json!(self.url));
        if redirect(&facts) {
            drop(response);
            Self::cleanup(host, signal, if self.image { 1_000 } else { 30_000 }).await;
            let what = if self.image { "Images" } else { "usage" };
            let cause = http::fault(
                "TypeError",
                format!("Codex {what} rejected a redirect before following it"),
            );
            return Err(self.failure("redirect", Some(status), Some(cause)));
        }
        if !(200..300).contains(&status) {
            drop(response);
            Self::cleanup(host, signal, if self.image { 1_000 } else { 30_000 }).await;
            return Err(self.failure("http", Some(status), None));
        }
        self.read_response(host, signal, response).await
    }

    async fn read_response(
        &self,
        host: &impl Host,
        signal: &AbortSignal,
        response: HttpResponse<impl ByteStream>,
    ) -> Result<Value, Value> {
        let status = response.status;
        match http::endpoint_json(response, signal, self.image, (self.max_bytes, self.max_chunks)).await {
            Ok(body) if self.image => image::decode(&body).map_err(Fault::task_value),
            Ok(body) => Ok(body),
            Err(error) => {
                if let Some(reason) = signal.reason() {
                    return Err(reason);
                }
                let kind = error.get("type").and_then(Value::as_str);
                if kind == Some("RangeError") {
                    Self::cleanup(host, signal, 30_000).await;
                }
                let result = standalone::failure(&json!({
                    "image": self.image, "status": status, "stage": "body",
                    "range": kind == Some("RangeError"), "syntax": kind == Some("SyntaxError"),
                    "typeError": kind == Some("TypeError"), "message": error.get("message"),
                }));
                if result.is_null() {
                    return Err(self.failure("network", None, Some(error)));
                }
                Err(self.attach_cause(result, error))
            }
        }
    }

    async fn cleanup(host: &impl Host, signal: &AbortSignal, timeout: u64) {
        let _ = race(host.call("cancel", Value::Null, signal), host.sleep(timeout, signal)).await;
    }

    fn failure(&self, stage: &str, status: Option<u16>, cause: Option<Value>) -> Value {
        let result = standalone::failure(&json!({ "image": self.image, "stage": stage, "status": status }));
        match cause {
            Some(cause) => self.attach_cause(result, cause),
            None => result,
        }
    }

    fn attach_cause(&self, mut result: Value, cause: Value) -> Value {
        if !self.image {
            put(&mut result, "cause", cause);
        }
        result
    }
}
