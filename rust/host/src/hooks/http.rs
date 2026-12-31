//! POST events with redirects disabled and a bounded reply.
use super::{HookDiagnostic, Options, Payload, TransportKind};
use crate::{
    Error, HookInput, HookOutput,
    core::node::hooks::native::{Headers, Response},
};
use reqwest::{Client, Url};
use std::{future::Future, path::PathBuf, pin::Pin, sync::Arc, time::Duration};

type Reply = Pin<Box<dyn Future<Output = Result<reqwest::Response, Error>> + Send>>;
type Fetch = dyn Fn(reqwest::Request) -> Reply + Send + Sync;

/// A reusable HTTP hook. Environment expansion is disabled by default.
#[derive(Clone)]
pub struct HttpHook {
    url: Url,
    client: Client,
    fetch: Option<Arc<Fetch>>,
    pub(super) headers: Headers,
    options: Options,
}

impl HttpHook {
    /// Create an HTTP hook with its own connection pool.
    pub fn new(url: impl AsRef<str>) -> Result<Self, Error> {
        let url = Url::parse(url.as_ref()).map_err(|err| Error::config(err.to_string()))?;
        let client = crate::client::new().map_err(|_| TransportKind::Http.failed())?;
        Ok(Self {
            url,
            client,
            fetch: None,
            headers: Headers::default(),
            options: Options::default(),
        })
    }

    /// Replace the built-in client for this hook. The default sends a POST with redirects disabled.
    /// The callback must not follow redirects. Cancellation or timeout drops the response future.
    /// Both transports apply the same status, byte limit and output checks.
    /// Only an explicit Error::HookHandler reaches the caller unchanged. Other failures become HTTP hook failed.
    pub fn fetch<F, Fut>(mut self, fetch: F) -> Self
    where
        F: Fn(reqwest::Request) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<reqwest::Response, Error>> + Send + 'static,
    {
        self.fetch = Some(Arc::new(move |request| Box::pin(fetch(request))));
        self
    }

    /// Set a header template. The hook protocol supplies the JSON media type.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.values.insert(name.into(), value.into());
        self
    }

    /// Permit expansion of exactly these environment variables in header values. Empty by default.
    pub fn allowed_env_vars(mut self, names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.headers.allow = names.into_iter().map(Into::into).collect();
        self
    }

    /// Deliver one event to this hook.
    pub async fn run(&self, input: HookInput) -> Result<HookOutput, Error> {
        self.options
            .wait(TransportKind::Http, &input, |limit| self.execute(&input, limit))
            .await
    }

    async fn execute(&self, input: &HookInput, limit: u64) -> Result<HookOutput, Error> {
        let path = self.options.cwd()?;
        let cwd = path.to_string_lossy();
        let mut payload = Payload::new(input, &cwd);
        let request = self.client.post(self.url.clone()).headers(self.header_map(&cwd)?);
        let failed = |_| TransportKind::Http.failed();
        let request = request
            .body(std::mem::take(&mut payload.text))
            .build()
            .map_err(failed)?;
        let mut reply = match &self.fetch {
            Some(fetch) => fetch(request).await.map_err(|err| TransportKind::Http.failure(err))?,
            None => self.client.execute(request).await.map_err(failed)?,
        };
        let length = reply
            .headers()
            .get("content-length")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let mut body = Response::start(reply.status().as_u16(), length, limit)?;
        while let Some(chunk) = reply.chunk().await.map_err(failed)? {
            body.push(&chunk)?;
        }
        body.finish(&payload, |issue| self.options.report(issue))
    }

    fn header_map(&self, cwd: &str) -> Result<reqwest::header::HeaderMap, Error> {
        use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
        let mut fields = HeaderMap::new();
        for (key, value) in self.headers.resolve(cwd, |key| std::env::var(key).ok())? {
            let key = HeaderName::from_bytes(key.as_bytes()).map_err(|_| TransportKind::Http.failed())?;
            let value = HeaderValue::from_str(value.trim()).map_err(|_| TransportKind::Http.failed())?;
            fields.insert(key, value);
        }
        Ok(fields)
    }

    /// Use an explicit working directory. Defaults to the process working directory.
    pub fn project_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.options.project = Some(path.into());
        self
    }

    /// Cap each output stream in bytes. Defaults to one MiB.
    pub fn max_output_bytes(mut self, bytes: u64) -> Self {
        self.options.bounds.bytes = Some(bytes);
        self
    }

    /// Set the hook's own deadline. Defaults to 60 seconds.
    pub fn timeout(mut self, time: Duration) -> Self {
        self.options.bounds.timeout = Some(time);
        self
    }

    /// Receive output diagnostics. They are ignored by default.
    pub fn on_diagnostic(mut self, report: impl Fn(HookDiagnostic) + Send + Sync + 'static) -> Self {
        self.options.diagnostic = Some(Arc::new(report));
        self
    }
}
