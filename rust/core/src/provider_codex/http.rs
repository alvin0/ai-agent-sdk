//! Bounded HTTP exchanges for the Codex service.
use super::catalog;
use crate::io::{AbortController, AbortSignal, ByteStream, Host, HostError, HttpRequest, HttpResponse};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exchange {
    url: String,
    #[serde(default = "get")]
    method: String,
    #[serde(default)]
    headers: Vec<(String, String)>,
    body: Option<String>,
    what: String,
    mode: String,
    timeout_ms: Option<u64>,
    max_bytes: Option<u64>,
    max_chunks: Option<u64>,
    max_models: Option<u64>,
}

fn get() -> String {
    "GET".into()
}

impl Exchange {
    pub async fn run(self, host: &impl Host, parent: &AbortSignal) -> Result<Value, Value> {
        if let Some(timeout) = self.timeout_ms {
            let controller = AbortController::child(parent);
            let signal = controller.signal();
            let deadline = fault("TimeoutError", "The operation was aborted due to timeout");
            let result = crate::provider_http::race(
                self.exchange(host, &signal),
                controller.timeout_after(host, timeout, deadline.clone()),
            )
            .await;
            return match result {
                Ok(value) => value,
                Err(Ok(())) => Err(deadline),
                Err(Err(error)) => Err(host_error(error, "")),
            };
        }
        self.exchange(host, parent).await
    }

    async fn exchange(self, host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
        let request = HttpRequest {
            url: self.url.clone(),
            method: self.method.clone(),
            headers: self.headers.clone(),
            body: self.body.clone().map(String::into_bytes),
        };
        let response = signal
            .race(host.fetch(request, signal))
            .await
            .map_err(|error| host_error(error, &self.what))?;
        let status = response.status;
        if self.mode == "open" {
            return Ok(json!(status));
        }
        if self.mode == "catalog" {
            if (300..400).contains(&status) {
                return Err(host_error(HostError::Redirect(Some(status)), &self.what));
            }
            if !(200..300).contains(&status) {
                return Ok(json!([]));
            }
        }
        let reader = ResponseReader {
            what: &self.what,
            max_bytes: self.max_bytes.unwrap_or(4_194_304),
            max_chunks: self.max_chunks.unwrap_or(10_000),
            allow_empty_body: self.mode == "text",
        };
        let text = reader.text(response, signal).await?;
        if self.mode == "text" {
            return Ok(json!(text));
        }
        let text = if self.mode == "catalog" {
            crate::js_json_utf16::encode(&text)
        } else {
            std::borrow::Cow::Borrowed(text.as_str())
        };
        let shape = if self.mode == "catalog" {
            crate::service_reply::Reply::Catalog
        } else {
            crate::service_reply::Reply::Whole
        };
        let body = reader.json_body(&text, shape)?;
        if self.mode != "catalog" {
            return Ok(body);
        }
        catalog::decode(&json!([body, self.max_models])).map_err(|error| {
            let mut value = json!(error);
            crate::provider_http::put(&mut value, "endpointProviderError", json!(true));
            value
        })
    }
}

pub(super) async fn endpoint_json(
    response: HttpResponse<impl ByteStream>,
    signal: &AbortSignal,
    image: bool,
    (max_bytes, max_chunks): (u64, u64),
) -> Result<Value, Value> {
    let reader = ResponseReader {
        what: if image { "Images response" } else { "usage response" },
        max_bytes,
        max_chunks,
        allow_empty_body: false,
    };
    reader.json_body(
        &reader.text(response, signal).await?,
        crate::service_reply::Reply::Whole,
    )
}

struct ResponseReader<'a> {
    what: &'a str,
    max_bytes: u64,
    max_chunks: u64,
    allow_empty_body: bool,
}

impl ResponseReader<'_> {
    fn json_body(&self, text: &str, shape: crate::service_reply::Reply) -> Result<Value, Value> {
        let body = shape
            .read(text)
            .map_err(|_| fault("SyntaxError", format!("Codex {} returned invalid JSON", self.what)))?;
        if !body.is_object() {
            return Err(fault("TypeError", format!("Codex {} must be a JSON object", self.what)));
        }
        Ok(body)
    }

    async fn text(&self, response: HttpResponse<impl ByteStream>, signal: &AbortSignal) -> Result<String, Value> {
        let max_bytes = self.max_bytes;
        let max_chunks = self.max_chunks;
        let declared = response
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, value)| value.trim().parse::<f64>().ok());
        if declared.is_some_and(|length| length.is_finite() && length > max_bytes as f64) {
            return Err(fault(
                "RangeError",
                format!("Codex {} exceeds the {max_bytes}-byte limit", self.what),
            ));
        }
        let mut body = response.body;
        if !body.is_present() && !self.allow_empty_body {
            return Err(fault("TypeError", format!("Codex {} returned no body", self.what)));
        }
        let mut data = Vec::new();
        let mut count = 0u64;
        let mut bytes = 0u64;
        while let Some(chunk) = signal
            .race(body.next_chunk())
            .await
            .map_err(|error| host_error(error, self.what))?
        {
            count += 1;
            if count > max_chunks {
                return Err(self.limit(max_chunks, "chunk"));
            }
            bytes = bytes.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
            if bytes > max_bytes {
                return Err(self.limit(max_bytes, "byte"));
            }
            data.extend(chunk);
        }
        let text = String::from_utf8_lossy(&data);
        Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
    }

    fn limit(&self, limit: u64, unit: &str) -> Value {
        let message = if self.what == "OAuth response" {
            "Codex OAuth response exceeds its configured resource limit".into()
        } else {
            format!("Codex {} exceeds the {limit}-{unit} limit", self.what)
        };
        fault("RangeError", message)
    }
}

pub(crate) fn host_error_callback(error: HostError) -> Value {
    host_error(error, "")
}

pub(crate) fn host_error(error: HostError, what: &str) -> Value {
    match error {
        HostError::Network(cause) | HostError::Callback(cause) | HostError::Aborted(cause) => cause,
        HostError::Redirect(_) => fault(
            "TypeError",
            format!("Codex {what} rejected a redirect before following it"),
        ),
        error => fault("Error", error.to_string()),
    }
}

pub(crate) fn fault(kind: &str, message: impl Into<String>) -> Value {
    json!({ "endpointProviderError": true, "type": kind, "message": message.into() })
}

pub(super) async fn oauth_text(response: HttpResponse<impl ByteStream>, signal: &AbortSignal) -> Result<String, Value> {
    let reader = ResponseReader {
        what: "OAuth response",
        max_bytes: u64::from(super::login::MAX_BYTES),
        max_chunks: u64::from(super::login::MAX_CHUNKS),
        allow_empty_body: true,
    };
    reader.text(response, signal).await
}
