use super::Material;
use super::{Error, Output, Provider, StreamChunk, TokioHost};
use crate::{
    TokioBody,
    core::{
        io::{AbortSignal, ByteStream, Host, HttpRequest, HttpResponse},
        provider_http::call::{Action, CallFailure, Credential, Exchange, Receipt, Ticket, http_date_ms},
    },
};
use std::{collections::BTreeMap, rc::Rc, time::Duration};
use tokio::task::{AbortHandle, JoinSet};

struct Reply {
    ticket: Ticket,
    receipt: Receipt,
    body: Option<TokioBody>,
}

impl Reply {
    fn new(ticket: Ticket, receipt: Receipt) -> Self {
        Self {
            ticket,
            receipt,
            body: None,
        }
    }
}

/// Each cancelled ticket retires its future. Dropping the set on stream
/// cancellation also releases any in-flight request and its response.
pub(super) struct Effects {
    host: Rc<TokioHost>,
    tasks: JoinSet<Reply>,
    handles: BTreeMap<Ticket, AbortHandle>,
    body: Option<TokioBody>,
    credential: Vec<(String, String)>,
    logger: Option<super::logging::Logger>,
    head: Option<Duration>,
}

impl Effects {
    pub(super) fn preload(&mut self, scheme: Credential, token: &str) -> Result<(), Error> {
        self.credential = vec![token_header(scheme, token)?];
        Ok(())
    }

    /// Own the resources for a single exchange.
    pub(super) fn new(host: Rc<TokioHost>, head: Option<Duration>, logger: Option<super::logging::Logger>) -> Self {
        Self {
            host,
            tasks: JoinSet::new(),
            handles: BTreeMap::new(),
            body: None,
            credential: Vec::new(),
            head,
            logger,
        }
    }

    /// Run I/O concurrently with any deadline that was issued in the same turn.
    pub(super) async fn issue(&mut self, action: Action, provider: &Provider, output: &Output) -> Result<(), Error> {
        match action {
            Action::Credential(ticket, _) if !self.credential.is_empty() => self.complete(ticket, Receipt::Ready),
            Action::Credential(ticket, scheme) => {
                self.credential = match (provider.credential)().await? {
                    Material::Project { token, .. } | Material::Token(token) => vec![token_header(scheme, &token)?],
                    #[cfg(feature = "wire-responses")]
                    Material::Headers(headers) => headers,
                };
                self.complete(ticket, Receipt::Ready);
            }
            Action::ResponseLog(ticket, record) => {
                let logger = self
                    .logger
                    .clone()
                    .ok_or_else(|| Error::host("Missing response logger"))?;
                let pending = super::logging::begin(logger, *record);
                self.start(ticket, async move {
                    if let Some(completion) = pending {
                        completion.await;
                    }
                    Reply::new(ticket, Receipt::Ready)
                });
            }
            Action::Send(ticket, mut request) => {
                request.headers.extend(self.credential.iter().cloned());
                self.start(ticket, send(self.host.clone(), ticket, request, self.head));
            }
            Action::Read(ticket, _) => {
                let body = self
                    .body
                    .take()
                    .ok_or_else(|| Error::host("Response reader is closed"))?;
                self.start(ticket, read(ticket, body));
            }
            Action::Wait(ticket, millis) => self.start(ticket, async move {
                tokio::time::sleep(Duration::from_millis(millis)).await;
                Reply::new(ticket, Receipt::Elapsed)
            }),
            Action::Chunks(ticket, chunks) => self.start(ticket, deliver(output.clone(), ticket, chunks)),
            Action::Cancel(ticket) => {
                if let Some(task) = self.handles.remove(&ticket) {
                    task.abort();
                }
            }
            Action::Close(_) => self.body = None,
            Action::ParseDate(ticket, value) => self.complete(ticket, Receipt::Date(http_date_ms(&value))),
        }
        Ok(())
    }

    /// Remove a token echoed by a provider before exposing its diagnostic.
    pub(super) fn failure(&self, mut failure: CallFailure) -> Error {
        for (name, value) in &self.credential {
            let secret = self.credential.len() == 1 || matches!(name.as_str(), "authorization" | "chatgpt-account-id");
            let token = value.strip_prefix("Bearer ").unwrap_or(value);
            if secret && !token.is_empty() {
                failure.message = failure.message.replace(token, "[redacted]");
            }
        }
        failure.into()
    }

    fn start(&mut self, ticket: Ticket, task: impl Future<Output = Reply> + 'static) {
        self.handles.insert(ticket, self.tasks.spawn_local(task));
    }

    fn complete(&mut self, ticket: Ticket, receipt: Receipt) {
        self.start(ticket, async move { Reply::new(ticket, receipt) });
    }

    /// Give the core all available receipts before its next poll. A late
    /// completion for a retired ticket cannot reopen the body.
    pub(super) async fn resume(&mut self, exchange: &mut Exchange) -> Result<(), Error> {
        let mut submitted = false;
        loop {
            let next = if submitted {
                self.tasks.try_join_next()
            } else {
                self.tasks.join_next().await
            };
            let Some(outcome) = next else { break };
            match outcome {
                Ok(reply) if self.handles.remove(&reply.ticket).is_some() => {
                    self.body = reply.body.or_else(|| self.body.take());
                    exchange.complete(reply.ticket, reply.receipt).map_err(super::invalid)?;
                    submitted = true;
                }
                Err(error) if !error.is_cancelled() => return Err(Error::host("HTTP effect failed")),
                _ => {}
            }
        }
        if submitted {
            Ok(())
        } else {
            Err(Error::host("HTTP exchange stalled"))
        }
    }
}

async fn deliver(output: Output, ticket: Ticket, chunks: Vec<StreamChunk>) -> Reply {
    let (ack, consumed) = tokio::sync::oneshot::channel();
    if output.send((chunks, ack)).await.is_err() || consumed.await.is_err() {
        return Reply::new(ticket, Receipt::Failed);
    }
    Reply::new(ticket, Receipt::Consumed)
}

async fn read(ticket: Ticket, mut body: TokioBody) -> Reply {
    match body.next_chunk().await {
        Ok(bytes) => Reply {
            ticket,
            receipt: Receipt::Bytes(bytes),
            body: Some(body),
        },
        Err(_) => Reply::new(ticket, Receipt::Failed),
    }
}

async fn send(host: Rc<TokioHost>, ticket: Ticket, request: HttpRequest, timeout: Option<Duration>) -> Reply {
    let signal = AbortSignal::default();
    let pending = host.fetch(request, &signal);
    let result = match timeout {
        None => pending.await,
        Some(limit) => match tokio::time::timeout(limit, pending).await {
            Ok(response) => response,
            Err(_) => return Reply::new(ticket, Receipt::HeadTimeout),
        },
    };
    let Ok(HttpResponse { status, headers, body }) = result else {
        return Reply::new(ticket, Receipt::Failed);
    };
    let receipt = Receipt::Head(HttpResponse {
        status,
        headers,
        body: body.is_some(),
    });
    Reply { ticket, receipt, body }
}

fn validate(scheme: &Credential, token: &str) -> Result<String, Error> {
    let token = token.trim();
    let codes = token.bytes();
    if crate::core::provider_http::policy::credential_allowed(codes.clone().min().zip(codes.max())) {
        return Ok(token.to_owned());
    }
    let message = match scheme {
        Credential::Bearer => "Invalid bearer token",
        Credential::Header(_) => "Invalid API key",
    };
    Err(Error::model("INVALID_CREDENTIAL", message))
}

fn token_header(scheme: Credential, value: &str) -> Result<(String, String), Error> {
    let token = validate(&scheme, value)?;
    Ok(match scheme {
        Credential::Bearer => ("authorization".into(), format!("Bearer {token}")),
        Credential::Header(name) => (name, token),
    })
}
