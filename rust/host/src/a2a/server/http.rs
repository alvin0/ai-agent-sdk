//! JSON and SSE response bodies for HTTP hosts.
use super::{A2aError, AgentServer, Incoming, Method, Result, ServerCallContext, TaskStore, TaskStream, identifier};
pub use crate::core::io::{HttpRequest, HttpResponse};

/// A single JSON document or an SSE subscription. No background HTTP writer is needed.
pub struct ServerBody(Body);
enum Body {
    Json(Option<Vec<u8>>),
    Stream(Box<(Incoming, String, TaskStream)>),
}
impl ServerBody {
    /// Read one encoded document or SSE record. Returns None at EOF.
    pub async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>> {
        match &mut self.0 {
            Body::Json(bytes) => Ok(bytes.take()),
            Body::Stream(state) => {
                let (rpc, name, stream) = state.as_mut();
                stream
                    .next_event()
                    .await?
                    .map(|event| rpc.event(name, &event))
                    .transpose()
            }
        }
    }
}
impl<S: TaskStore + 'static> AgentServer<S> {
    /// Route card discovery or a JSON-RPC POST after the HTTP host authenticates the caller.
    /// The host should cap incoming bodies before buffering them.
    pub async fn handle_http(
        &self,
        caller: &ServerCallContext,
        request: HttpRequest,
    ) -> Result<HttpResponse<ServerBody>> {
        let body = match request.method.as_str() {
            "GET"
                if request
                    .url
                    .split('?')
                    .next()
                    .is_some_and(|url| url.ends_with("/.well-known/agent-card.json")) =>
            {
                Body::Json(Some(serde_json::to_vec(&self.card)?))
            }
            "POST" => self.rpc(caller, request.body.as_deref().unwrap_or_default()).await?,
            _ => return Ok(response(404, Body::Json(Some(b"{}".to_vec())))),
        };
        Ok(response(200, body))
    }

    /// Serve a unary JSON-RPC 2.0 request. Use handle_http for SSE.
    pub async fn handle_json_rpc(&self, caller: &ServerCallContext, body: &[u8]) -> Result<Vec<u8>> {
        let rpc = Incoming::parse(body, self.options.max_input_bytes)?;
        self.unary(caller, &rpc, rpc.method(caller)?).await
    }

    async fn rpc(&self, caller: &ServerCallContext, body: &[u8]) -> Result<Body> {
        let rpc = Incoming::parse(body, self.options.max_input_bytes)?;
        let stream = match rpc.method(caller)? {
            Method::Stream(input) => self.dispatch(caller, input, Some(history(&rpc)?)).await?.stream,
            Method::Subscribe(id) => self.subscribe_to_task(caller, &id).await?,
            method => return Ok(Body::Json(Some(self.unary(caller, &rpc, method).await?))),
        };
        Ok(Body::Stream(Box::new((rpc, self.card.name.clone(), stream))))
    }
    async fn unary(&self, caller: &ServerCallContext, request: &Incoming, method: Method) -> Result<Vec<u8>> {
        let task = match method {
            Method::Send(input) => Some(
                self.dispatch(caller, input, Some(history(request)?))
                    .await?
                    .wait()
                    .await?,
            ),
            Method::Get(id) => self.store.load(&id, caller).await?,
            Method::Cancel(id) => self.cancel_and_wait(caller, &id).await?,
            Method::Refuse | Method::Stream(_) | Method::Subscribe(_) => None,
        };
        request.reply(&self.card.name, task.as_ref())
    }
}
fn history(request: &Incoming) -> Result<super::History> {
    let time =
        crate::login::timestamp(std::time::SystemTime::now()).map_err(|_| A2aError("Invalid system time".into()))?;
    Ok(request.history(identifier()?, time))
}
fn response(status: u16, body: Body) -> HttpResponse<ServerBody> {
    let media = match body {
        Body::Stream(_) => "text/event-stream",
        Body::Json(_) => "application/json",
    };
    HttpResponse {
        status,
        headers: vec![("content-type".into(), media.into())],
        body: ServerBody(body),
    }
}
