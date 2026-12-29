use super::{Error, Output, Provider, TokioHost};
use crate::{
    TokioBody,
    core::{
        io::{AbortSignal, ByteStream, Host, HttpRequest, HttpResponse},
        provider_http::call::{Action, Credential, Receipt, Ticket},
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
    bearer: Option<String>,
}

impl Effects {
    /// Own the resources for a single exchange.
    pub(super) fn new(host: Rc<TokioHost>) -> Self {
        Self {
            host,
            tasks: JoinSet::new(),
            handles: BTreeMap::new(),
            body: None,
            bearer: None,
        }
    }

    /// Run I/O concurrently with any deadline that was issued in the same turn.
    pub(super) async fn issue(&mut self, action: Action, provider: &Provider, output: &Output) -> Result<(), Error> {
        match action {
            Action::Credential(ticket, Credential::Bearer) => {
                let token = (provider.credential)().await?;
                let token = token.trim();
                let codes = token.bytes();
                let bounds = codes.clone().min().zip(codes.max());
                if !crate::core::provider_http::policy::credential_allowed(bounds) {
                    return Err(Error::model("INVALID_CREDENTIAL", "Invalid bearer token"));
                }
                self.bearer = Some(format!("Bearer {token}"));
                self.complete(ticket, Receipt::Ready);
            }
            Action::Credential(_, _) => return Err(Error::config("Expected a bearer credential")),
            Action::Send(ticket, mut request) => {
                if let Some(value) = &self.bearer {
                    request.headers.push(("authorization".into(), value.clone()));
                }
                self.start(ticket, send(self.host.clone(), ticket, request));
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
            Action::Chunks(ticket, chunks) => {
                for chunk in chunks {
                    output
                        .send(Ok(chunk))
                        .await
                        .map_err(|_| Error::host("Stream dropped"))?;
                }
                self.complete(ticket, Receipt::Consumed);
            }
            Action::Cancel(ticket) => {
                if let Some(task) = self.handles.remove(&ticket) {
                    task.abort();
                }
            }
            Action::Close(_) => self.body = None,
            Action::ParseDate(ticket, _) => self.complete(ticket, Receipt::Date(None)),
        }
        Ok(())
    }

    fn start(&mut self, ticket: Ticket, task: impl Future<Output = Reply> + 'static) {
        self.handles.insert(ticket, self.tasks.spawn_local(task));
    }

    fn complete(&mut self, ticket: Ticket, receipt: Receipt) {
        self.start(ticket, async move { Reply::new(ticket, receipt) });
    }

    /// Ignore a late completion after the exchange cancelled its timer or read.
    pub(super) async fn next(&mut self) -> Result<(Ticket, Receipt), Error> {
        while let Some(outcome) = self.tasks.join_next().await {
            match outcome {
                Ok(reply) if self.handles.remove(&reply.ticket).is_some() => {
                    self.body = reply.body.or_else(|| self.body.take());
                    return Ok((reply.ticket, reply.receipt));
                }
                Err(error) if !error.is_cancelled() => return Err(Error::host("HTTP effect failed")),
                _ => {}
            }
        }
        Err(Error::host("HTTP exchange stalled"))
    }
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

async fn send(host: Rc<TokioHost>, ticket: Ticket, request: HttpRequest) -> Reply {
    let Ok(HttpResponse { status, headers, body }) = host.fetch(request, &AbortSignal::default()).await else {
        return Reply::new(ticket, Receipt::Failed);
    };
    let receipt = Receipt::Head(HttpResponse {
        status,
        headers,
        body: body.is_some(),
    });
    Reply { ticket, receipt, body }
}
