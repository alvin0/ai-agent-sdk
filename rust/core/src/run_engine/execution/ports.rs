//! Typed backend and persistence effects for the execution driver.
use super::{
    Cancel, Error, Future, LocalTool, Pin, Port, Receipt, Rejection, ToolExecution, ToolExecutionBackend,
    ToolExecutionRequest, ToolExecutionStore, ToolOperation, ToolOperationClaim, ToolResult, ToolReview,
};

type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

pub(super) trait Store: Send + Sync {
    fn claim<'a>(&'a self, operation: &'a ToolOperation, cancel: Cancel) -> Pending<'a, ToolOperationClaim>;
    fn complete<'a>(&'a self, operation: &'a ToolOperation, reply: &'a ToolResult, cancel: Cancel) -> Pending<'a, ()>;
}
impl<T: ToolExecutionStore> Store for T {
    fn claim<'a>(&'a self, operation: &'a ToolOperation, cancel: Cancel) -> Pending<'a, ToolOperationClaim> {
        Box::pin(ToolExecutionStore::claim(self, operation, cancel))
    }
    fn complete<'a>(&'a self, operation: &'a ToolOperation, reply: &'a ToolResult, cancel: Cancel) -> Pending<'a, ()> {
        Box::pin(ToolExecutionStore::complete(self, operation, reply, cancel))
    }
}

pub(super) trait Backend: Send + Sync {
    fn run(&self, request: ToolExecutionRequest, local: LocalTool) -> Pending<'_, ToolResult>;
}

impl<T: ToolExecutionBackend> Backend for T {
    fn run(&self, request: ToolExecutionRequest, local: LocalTool) -> Pending<'_, ToolResult> {
        Box::pin(ToolExecutionBackend::execute(self, request, local))
    }
}

pub(super) struct Invocation<'a> {
    pub(super) config: &'a ToolExecution,
    pub(super) call: ToolReview,
    pub(super) local: Option<LocalTool>,
}

impl Port for Invocation<'_> {
    type Error = Error;
    type Id = String;
    type Operation = ToolOperation;
    type Reply = ToolResult;
    type Saved = (ToolOperation, Option<Box<ToolResult>>);

    fn reject(&self, why: Rejection) -> Error {
        why.into()
    }

    fn identifier(&self) -> Result<(String, Option<f64>), Error> {
        let id = (self.config.id)(&self.call);
        let units = id.encode_utf16().count();
        Ok((id, u32::try_from(units).ok().map(f64::from)))
    }

    fn snapshot(&self, id: String) -> Result<ToolOperation, Error> {
        Ok(ToolOperation {
            operation_id: id,
            tool_name: self.call.tool_name.clone(),
            args: self.call.args.clone(),
            identity: self.config.identity.as_ref().clone(),
        })
    }

    fn aborted(&self) -> Result<bool, Error> {
        Ok(self.call.context.cancel.reason().is_some())
    }
    fn durable(&self) -> Result<bool, Error> {
        Ok(self.config.store.is_some())
    }
    fn lossless(&self, _operation: &ToolOperation) -> Result<bool, Error> {
        Ok(true)
    }

    async fn claim(&mut self, operation: &ToolOperation) -> Result<Receipt<Self::Saved>, Error> {
        let store = self
            .config
            .store
            .as_ref()
            .ok_or_else(|| Error::host("missing claim handler"))?;
        let claim = store.claim(operation, self.call.context.cancel.clone()).await?;
        Ok(match claim {
            ToolOperationClaim::Claimed => Receipt::Claimed,
            ToolOperationClaim::Completed { operation, result } => Receipt::Saved((operation, Some(result))),
            ToolOperationClaim::Unknown { operation } => Receipt::Saved((operation, None)),
        })
    }

    fn matches(&self, operation: &ToolOperation, old: &Self::Saved) -> Result<bool, Error> {
        Ok(operation == &old.0)
    }

    fn recovered(&self, old: Self::Saved) -> Result<Option<ToolResult>, Error> {
        Ok(old.1.map(|result| *result))
    }

    async fn execute(&mut self, operation: &ToolOperation) -> Result<ToolResult, Error> {
        let local = self
            .local
            .take()
            .ok_or_else(|| Error::host("continuation has already run"))?;
        let request = ToolExecutionRequest {
            operation: operation.clone(),
            signal: self.call.context.cancel.clone(),
        };
        self.config.backend.run(request, local).await
    }

    async fn complete(&mut self, operation: &ToolOperation, reply: &ToolResult) -> Result<(), Error> {
        if let Some(store) = &self.config.store {
            store
                .complete(operation, reply, self.call.context.cancel.clone())
                .await?;
        }
        Ok(())
    }
}
