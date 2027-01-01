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
                match stream.receive().await {
                    Ok(update) => Ok(update.map(|event| rpc.event(name, &event))),
                    Err(error) => {
                        let bytes = rpc.error(error.into());
                        let frame = format!("data: {}\n\n", String::from_utf8_lossy(&bytes));
                        self.0 = Body::Json(None);
                        Ok(Some(frame.into_bytes()))
                    }
                }
            }
        }
    }
}
impl<S: TaskStore + 'static> AgentServer<S> {
    /// Route card discovery or a JSON-RPC POST after the HTTP host authenticates the caller.
    /// The host should cap incoming bodies before buffering them.
    /// As for [Self::handle_json_rpc], JSON nesting must be less than 128.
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

    /// Serve a unary JSON-RPC 2.0 request. Protocol failures are encoded in the response.
    /// Requests must nest fewer than 128 arrays and objects including the RPC
    /// envelope. Deeper inputs return Invalid Params with a recursion limit message.
    pub async fn handle_json_rpc(&self, caller: &ServerCallContext, body: &[u8]) -> Result<Vec<u8>> {
        let request = match Incoming::parse(body, self.options.max_input_bytes) {
            Ok(rpc) => rpc,
            Err(bytes) => return Ok(bytes),
        };
        let owner = request.caller(caller.clone());
        if request.streaming() {
            return Ok(request.error(Fault::unsupported("Streaming requires the HTTP transport.")));
        }
        let reply = self.route(&request, &owner).await.unwrap_or_else(|e| request.error(e));
        Ok(reply)
    }
    async fn rpc(&self, caller: &ServerCallContext, body: &[u8]) -> Result<Body> {
        let request = match Incoming::parse(body, self.options.max_input_bytes) {
            Ok(rpc) => rpc,
            Err(bytes) => return Ok(Body::Json(Some(bytes))),
        };
        let owner = request.caller(caller.clone());
        if request.streaming() {
            return Ok(match self.stream(&request, &owner).await {
                Ok(stream) => Body::Stream(Box::new((request, self.card.name.clone(), stream))),
                Err(fault) => Body::Json(Some(request.error(fault))),
            });
        }
        let reply = self.route(&request, &owner).await.unwrap_or_else(|e| request.error(e));
        Ok(Body::Json(Some(reply)))
    }
    async fn stream(&self, request: &Incoming, owner: &ServerCallContext) -> Rpc<TaskStream> {
        match request.method(owner, &self.card)? {
            Method::Send(input) => Ok(self.start(request, owner, input).await?.stream),
            Method::Subscribe(id) => {
                let stream = self.subscribe_to_task(owner, &id).await;
                if let Ok(stream) = stream {
                    return Ok(stream);
                }
                let task = self.lookup(owner, &id).await?;
                request.check_target(&task)?;
                Ok(TaskStream::snapshot(task))
            }
            _ => Err(Fault::unsupported("Not a streaming operation.")),
        }
    }
    async fn canceled_task(&self, owner: &ServerCallContext, id: &str) -> Rpc<super::Task> {
        if let Some(task) = self.cancel_and_wait(owner, id).await? {
            return Ok(task);
        }
        let task = self.lookup(owner, id).await?;
        if task.state != super::TaskState::Canceled {
            return Err(Fault::finished(id));
        }
        Ok(task)
    }
    async fn route(&self, request: &Incoming, owner: &ServerCallContext) -> Rpc<Vec<u8>> {
        let task = match request.method(owner, &self.card)? {
            Method::Send(input) => {
                let mut pending = self.start(request, owner, input).await?;
                let reply = if request.configuration().return_immediately {
                    pending.stream.initial().await?
                } else {
                    pending.wait().await?.ok_or_else(Fault::empty_execution)?
                };
                match reply {
                    super::ServerReply::Task(task) => task,
                    super::ServerReply::Message(message) => return Ok(request.message(&message)),
                }
            }
            Method::Get(id) => self.lookup(owner, &id).await?,
            Method::Cancel(id) => self.canceled_task(owner, &id).await?,
            Method::List(query) => {
                let page = self.store.list(&query, owner).await?;
                return Ok(request.page(&self.card.name, &query, page));
            }
            Method::Extended => {
                let card = self
                    .extended
                    .as_ref()
                    .map(|extended| if owner.is_authenticated() { extended } else { &self.card });
                return request.extended(card);
            }
            Method::Subscribe(_) => return Err(Fault::unsupported("Subscription requires streaming.")),
        };
        Ok(request.reply(&self.card.name, &task))
    }
    async fn lookup(&self, owner: &ServerCallContext, id: &str) -> Rpc<super::Task> {
        self.store.load(id, owner).await?.ok_or_else(|| Fault::missing(id))
    }
    async fn start(
        &self,
        request: &Incoming,
        owner: &ServerCallContext,
        mut input: super::SendMessage,
    ) -> Rpc<super::Pending> {
        let prior = match request.target() {
            None => None,
            Some(id) => {
                let task = self.lookup(owner, id).await?;
                request.check_target(&task)?;
                input.context_id = Some(task.context_id.clone());
                Some(task)
            }
        };
        let time = crate::login::timestamp(std::time::SystemTime::now())
            .map_err(|_| A2aError("Invalid system time".into()))?;
        let history = request.history(identifier()?, time, prior.as_ref());
        let seed = super::Submission {
            prior,
            history: Some(history),
            configuration: request.configuration(),
        };
        Ok(self.dispatch(owner, input, seed).await?)
    }

    /// Disable streaming for this HTTP interface. The default comes from the supplied card.
    pub fn streaming(mut self, enabled: bool) -> Self {
        self.card.set_capability("streaming", enabled);
        self
    }
    /// Return an extended card only to authenticated callers. Disabled by default.
    pub fn extended_card(mut self, card: super::AgentCard) -> Self {
        self.card.set_capability("extendedAgentCard", true);
        self.extended = Some(card);
        self
    }
}
use crate::core::a2a::fault::Fault;
type Rpc<T> = std::result::Result<T, Fault>;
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
