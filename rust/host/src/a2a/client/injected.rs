//! Application-owned clients operate on logical messages with an opaque request context.
use super::{
    AgentCard, AgentLink, ClientEvent, ClientResponse, Limit, LinkBuilder, Outbound, Outcome, ReadFuture, Reply,
    Result, SendMessage, Updates,
};
use crate::{Cancel, core::a2a::links::OUTPUT_MODES, observability::Logger};
use std::{
    any::{Any, TypeId},
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

/// One caller-owned value per Rust type. No context values are serialized or logged.
#[derive(Clone, Default)]
pub struct ClientCallContext(HashMap<TypeId, Arc<dyn Any + Send + Sync>>);
impl ClientCallContext {
    /// Store a value, replacing any prior value of the same type.
    pub fn insert<T: Send + Sync + 'static>(&mut self, value: T) {
        self.0.insert(TypeId::of::<T>(), Arc::new(value));
    }
    /// Borrow a value of the requested type, if supplied.
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.0.get(&TypeId::of::<T>())?.downcast_ref()
    }
}

/// Options for a single send. Defaults to no overrides and a fresh cancellation signal.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct RequestOptions {
    /// Only visible to the injected client. Empty by default.
    pub context: ClientCallContext,
    /// Overrides link parameters with matching keys for this send.
    pub service_parameters: BTreeMap<String, String>,
    /// Cancels this request, including stream reads.
    pub signal: Cancel,
    /// Optional application logger in place of the link logger.
    pub logger: Option<Logger>,
}

/// A validated message for an application-provided A2A transport.
#[non_exhaustive]
pub struct ClientCall {
    /// Includes sender attribution and any remembered context.
    pub message: SendMessage,
    /// Whether the caller requested streamed updates.
    pub streaming: bool,
    /// Optional history window.
    pub history_length: Option<u32>,
    /// Text and JSON by default.
    pub accepted_output_modes: Vec<String>,
    /// Options with the link defaults applied.
    pub options: RequestOptions,
}

/// A logical client without any HTTP or card discovery requirement.
#[derive(Clone)]
pub struct Client(Arc<dyn Fn(ClientCall) -> ReadFuture<'static, ClientResponse> + Send + Sync>);
impl Client {
    /// Wrap a send operation. Cancellation drops the pending future and any open stream.
    pub fn new<F>(send: impl Fn(ClientCall) -> F + Send + Sync + 'static) -> Self
    where
        F: Future<Output = Result<ClientResponse>> + Send + 'static,
    {
        Self(Arc::new(move |call| Box::pin(send(call))))
    }
}
/// Create one client after card validation and before registration.
pub type ClientFactory = Box<dyn FnOnce(AgentCard) -> ReadFuture<'static, Client> + Send>;
impl LinkBuilder {
    /// Use a logical client directly. Supply an agent id and omit the URL and card.
    pub fn client(mut self, client: Client) -> Self {
        self.client = Some(client);
        self
    }
    /// Override client creation for a supplied or discovered agent card.
    pub fn client_factory<F>(mut self, create: impl FnOnce(AgentCard) -> F + Send + 'static) -> Self
    where
        F: Future<Output = Result<Client>> + Send + 'static,
    {
        self.factory = Some(Box::new(move |card| Box::pin(create(card))));
        self
    }
    /// Receive discovery, registration, send and removal logs. Disabled by default.
    pub fn logger(mut self, logger: Logger) -> Self {
        self.logger = Some(logger);
        self
    }
}
impl AgentLink {
    /// Send with scoped cancellation, logging, parameters and client-only context.
    pub async fn send_with_options(
        &mut self,
        input: SendMessage,
        mut options: RequestOptions,
    ) -> Result<super::AgentReply> {
        let events = self
            .events
            .scoped(options.logger.take().or_else(|| self.logger.clone()));
        let mut fields = self.options.service_parameters.clone();
        fields.append(&mut options.service_parameters);
        options.service_parameters = fields;
        self.execute(input, &events, options).await
    }

    pub(super) async fn invoke(
        &self,
        client: &Client,
        call: &mut Outbound,
        (options, limit): (RequestOptions, &Limit<'_>),
    ) -> Outcome<Reply> {
        let message = call
            .message
            .take()
            .ok_or_else(|| super::A2aError("A2A request already consumed".into()))?;
        let modes = self
            .options
            .accepted_output_modes
            .clone()
            .unwrap_or_else(|| OUTPUT_MODES.into_iter().map(String::from).collect());
        let request = ClientCall {
            message,
            options,
            streaming: self.options.streaming == Some(true),
            history_length: self.options.history_length,
            accepted_output_modes: modes,
        };
        let response = limit.run(client.0(request)).await?;
        limit.check()?;
        let mut stream = match response {
            ClientResponse::Unary(event) => return Ok(Reply::Typed(event)),
            ClientResponse::Stream(stream) => stream,
        };
        let mut updates = Box::new(Updates::new(call, &self.options));
        while let Some(event) = limit.run(stream.next()).await? {
            limit.check()?;
            let update = ClientEvent::into_update(event, &self.id)?;
            updates.accept(update, |event| {
                (self.listen)(event);
                limit.check()
            })?;
        }
        limit.check()?;
        Ok(Reply::Stream(updates))
    }
}
