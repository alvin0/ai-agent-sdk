//! Native pooling and application-owned transports share the redirect and body rules.
use super::super::url;
use super::{A2aError, HttpRequest, HttpResponse, LinkOptions, Result};
use crate::core::a2a::links;
use std::{collections::VecDeque, pin::Pin, sync::Arc};
use tokio::time::{Duration, timeout};

/// A cancellable read or cleanup operation. Dropping the reader releases the HTTP connection.
pub type ReadFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

/// One HTTP response body. Return None at EOF. Interrupted reads are followed by cancel.
pub trait ResponseBody: Send {
    /// Resolve one chunk of bytes.
    fn next_chunk(&mut self) -> ReadFuture<'_, Option<Vec<u8>>>;
    /// Release the body on early termination. The default needs no asynchronous teardown.
    fn cancel(&mut self) -> ReadFuture<'_, ()> {
        Box::pin(std::future::ready(Ok(())))
    }
}
impl ResponseBody for VecDeque<Vec<u8>> {
    fn next_chunk(&mut self) -> ReadFuture<'_, Option<Vec<u8>>> {
        Box::pin(std::future::ready(Ok(self.pop_front())))
    }
}
impl ResponseBody for Option<reqwest::Response> {
    fn next_chunk(&mut self) -> ReadFuture<'_, Option<Vec<u8>>> {
        Box::pin(async {
            let Some(body) = self else {
                return Ok(None);
            };
            let bytes = body
                .chunk()
                .await
                .map_err(|_| A2aError("A2A body read failed".into()))?;
            Ok(bytes.map(|chunk| chunk.to_vec()))
        })
    }
}
type Body = Box<dyn ResponseBody>;
type Fetch = Arc<dyn Fn(HttpRequest) -> ReadFuture<'static, HttpResponse<Body>> + Send + Sync>;
type Validator = Arc<dyn Fn(&str) -> Result<()> + Send + Sync>;

#[derive(Default)]
pub(super) struct Transport {
    fetch: Option<Fetch>,
    validate: Option<Validator>,
}
impl Transport {
    pub(super) fn check(&mut self, validator: impl Fn(&str) -> Result<()> + Send + Sync + 'static) {
        self.validate = Some(Arc::new(validator));
    }
    pub(super) fn install<F, B>(&mut self, fetch: impl Fn(HttpRequest) -> F + Send + Sync + 'static)
    where
        F: Future<Output = Result<HttpResponse<B>>> + Send + 'static,
        B: ResponseBody + 'static,
    {
        self.fetch = Some(Arc::new(move |request| {
            let future = fetch(request);
            Box::pin(async move {
                let response = future.await?;
                let body: Body = Box::new(response.body);
                Ok(HttpResponse {
                    status: response.status,
                    headers: response.headers,
                    body,
                })
            })
        }));
    }
    pub(super) fn init(&mut self) -> Result<()> {
        if self.fetch.is_some() {
            return Ok(());
        }
        let http = crate::client::new().map_err(|_| A2aError("Unable to build A2A client".into()))?;
        self.install(move |request| {
            let client = http.clone();
            async move {
                crate::client::exchange(&client, request)
                    .await
                    .map_err(|_| A2aError("A2A transport failed".into()))
            }
        });
        Ok(())
    }
    pub(super) fn endpoint(&self, options: &LinkOptions, raw: &str) -> Result<reqwest::Url> {
        let parsed = url(options, raw, "endpoint")?;
        if let Some(validate) = &self.validate {
            validate(parsed.as_str())?;
        }
        Ok(parsed)
    }
    pub(super) async fn open(&self, options: &LinkOptions, mut request: HttpRequest) -> Result<Reader> {
        let fetch = self
            .fetch
            .as_ref()
            .ok_or_else(|| A2aError("Missing A2A transport".into()))?;
        let mut current = self.endpoint(options, &request.url)?;
        let mut hop = 0;
        loop {
            let response = fetch(request.clone()).await?;
            if (200..300).contains(&response.status) {
                return checked_body(response, options).await;
            }
            let location = response
                .headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("location"))
                .map(|(_, v)| v.as_str());
            let redirect = options.redirect(response.status, hop, location);
            cancel(response.body, options.teardown_timeout_ms).await?;
            let Some(location) = redirect? else {
                return Err(A2aError(format!(
                    "A2A HTTP request failed with status {}",
                    response.status
                )));
            };
            let url = current
                .join(&location)
                .map_err(|_| A2aError("Invalid A2A redirect URL".into()))?;
            let next = self.endpoint(options, url.as_str())?;
            links::redirected(&mut request, response.status, current.origin() != next.origin());
            request.url = next.to_string();
            current = next;
            hop += 1;
        }
    }
}
// A queued team operation can drop the whole read future on cancellation.
// Transfer cleanup to the runtime even if the caller stops awaiting it.
pub(super) struct Reader {
    body: Option<Body>,
    teardown_ms: u32,
}
impl Reader {
    pub(super) fn body(&mut self) -> Result<&mut (dyn ResponseBody + 'static)> {
        self.body
            .as_deref_mut()
            .ok_or_else(|| A2aError("A2A response body already closed".into()))
    }

    pub(super) async fn finish(mut self, failed: bool) -> Result<()> {
        if let Some(body) = self.body.take()
            && failed
        {
            return tokio::spawn(cancel(body, self.teardown_ms))
                .await
                .map_err(|_| A2aError("A2A stream teardown failed".into()))?;
        }
        Ok(())
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        if let Some(body) = self.body.take()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            runtime.spawn(cancel(body, self.teardown_ms));
        }
    }
}

async fn cancel(mut body: Body, ms: u32) -> Result<()> {
    let _settled = timeout(Duration::from_millis(ms.into()), body.cancel())
        .await
        .map_err(|_| A2aError(format!("A2A stream teardown exceeded {ms}ms")))?;
    Ok(())
}
pub(super) async fn bytes(
    body: &mut dyn ResponseBody,
    options: &LinkOptions,
    limit: &super::Limit<'_>,
) -> super::Outcome<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = limit.next(body).await? {
        options.check_size(bytes.len().saturating_add(chunk.len()))?;
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn checked_body(response: HttpResponse<Body>, options: &LinkOptions) -> Result<Reader> {
    let size = response
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok());
    if let Some(size) = size
        && let Err(error) = options.check_size(size)
    {
        cancel(response.body, options.teardown_timeout_ms).await?;
        return Err(error);
    }
    Ok(Reader {
        body: Some(response.body),
        teardown_ms: options.teardown_timeout_ms,
    })
}

impl ResponseBody for super::super::ServerBody {
    fn next_chunk(&mut self) -> ReadFuture<'_, Option<Vec<u8>>> {
        Box::pin(self.next_chunk())
    }
}
