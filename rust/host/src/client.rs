//! Share the system certificates across clients, never their connections or TLS session state.
pub(crate) mod worker;
use crate::{
    core::io::{HostError, HttpRequest, HttpResponse},
    network_error,
};
use reqwest::{Certificate, Client, Method, redirect::Policy};
use std::sync::{Arc, Mutex};

type Roots = Arc<[Certificate]>;

type Configure<'a> = dyn Fn(reqwest::ClientBuilder) -> reqwest::ClientBuilder + 'a;

pub(super) fn build(roots: &[Certificate], configure: &Configure<'_>) -> Result<Client, HostError> {
    let builder = Client::builder()
        .redirect(Policy::none())
        .tls_built_in_root_certs(false);
    configure(
        roots
            .iter()
            .cloned()
            .fold(builder, reqwest::ClientBuilder::add_root_certificate),
    )
    .build()
    .map_err(crate::network_error)
}

fn first_client(roots: &mut Vec<Certificate>, configure: &Configure<'_>) -> Result<Client, HostError> {
    let error = match build(roots, configure) {
        Ok(client) => return Ok(client),
        Err(error) => error,
    };
    // reqwest validates DER at build time. Its native loader skips malformed entries in mixed stores.
    roots.retain(|root| build(std::slice::from_ref(root), &std::convert::identity).is_ok());
    if roots.is_empty() {
        return Err(error);
    }
    build(roots, configure)
}

/// Build a fresh pool. Serialize only the initial read and validation of the system store.
pub(super) fn new() -> Result<Client, HostError> {
    configured(&std::convert::identity)
}

/// Construct a client with the same validated system certificate store.
pub(super) fn configured(configure: &Configure<'_>) -> Result<Client, HostError> {
    static ROOTS: Mutex<Option<Roots>> = Mutex::new(None);
    let mut cached = ROOTS.lock().map_err(|_| HostError::Network("builder error".into()))?;
    if let Some(roots) = cached.clone() {
        drop(cached);
        return build(&roots, configure);
    }
    let loaded = rustls_native_certs::load_native_certs();
    let mut roots = loaded
        .certs
        .iter()
        .filter_map(|der| Certificate::from_der(der).ok())
        .collect::<Vec<_>>();
    if roots.is_empty() && !loaded.certs.is_empty() {
        return Err(HostError::Network("builder error".into()));
    }
    let client = first_client(&mut roots, configure)?;
    // An unreadable store with no certificates permits plain HTTP, but the next construction must retry.
    if !roots.is_empty() || loaded.errors.is_empty() {
        *cached = Some(roots.into());
    }
    Ok(client)
}

#[derive(Clone)]
pub(super) enum Transport {
    Direct(Client),
    #[cfg(all(
        feature = "http2",
        any(
            feature = "wire-responses",
            feature = "wire-openai-chat-completions",
            feature = "wire-anthropic-messages",
            feature = "wire-gemini-interactions"
        )
    ))]
    Pooled(crate::http2::Http2Client),
}

impl From<Client> for Transport {
    fn from(client: Client) -> Self {
        Self::Direct(client)
    }
}

impl Transport {
    pub(super) async fn exchange(
        &self,
        request: HttpRequest,
    ) -> Result<HttpResponse<Option<reqwest::Response>>, HostError> {
        match self {
            Self::Direct(client) => exchange(client, request).await,
            #[cfg(all(
                feature = "http2",
                any(
                    feature = "wire-responses",
                    feature = "wire-openai-chat-completions",
                    feature = "wire-anthropic-messages",
                    feature = "wire-gemini-interactions"
                )
            ))]
            Self::Pooled(pool) => pool.exchange(request).await,
        }
    }
}

/// Execute one request without following redirects. The caller owns cancellation.
pub(super) async fn exchange(
    client: &Client,
    request: HttpRequest,
) -> Result<HttpResponse<Option<reqwest::Response>>, HostError> {
    observed(client, request, |_| {}).await
}

pub(super) async fn observed(
    client: &Client,
    request: HttpRequest,
    version: impl FnOnce(bool),
) -> Result<HttpResponse<Option<reqwest::Response>>, HostError> {
    let method = Method::from_bytes(request.method.as_bytes()).map_err(|error| HostError::Other(error.to_string()))?;
    let head = method == Method::HEAD;
    let mut builder = client.request(method, request.url);
    for (name, value) in request.headers {
        builder = builder.header(name, value);
    }
    if let Some(body) = request.body {
        builder = builder.body(body);
    }

    let response = builder.send().await.map_err(network_error)?;
    version(response.version() == reqwest::Version::HTTP_2);
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            let value: String = value.as_bytes().iter().copied().map(char::from).collect();
            (name.to_string(), value)
        })
        .collect();
    let body = (!head && !matches!(status, 101 | 103 | 204 | 205 | 304)).then_some(response);
    Ok(HttpResponse { status, headers, body })
}
