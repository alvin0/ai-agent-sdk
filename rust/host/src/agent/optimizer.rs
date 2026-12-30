//! Host callbacks and handles for a context optimizer.
mod observations;
use crate::{
    Cancel, Error, History, Message,
    core::memory::archive::{
        ArchiveRequest, ContextMilestone, ContextOptimizationMetrics, ContextOptimizerOptions, Controller,
        ProjectionInput,
    },
    spill::{ReadSpillTool, SpillStore},
};
use std::{future::Future, pin::Pin, sync::Arc};

type Work = Pin<Box<dyn Future<Output = Result<(), Error>> + Send>>;
type Archive = Arc<dyn Fn(ArchiveRequest) -> Work + Send + Sync>;

/// A projection controller for one history. All clones share the same queue, metrics and disposal.
#[derive(Clone)]
pub struct ContextOptimizer {
    controller: Arc<Controller>,
    store: Arc<dyn SpillStore>,
    archive: Option<Archive>,
    identify: Option<observations::Identify>,
    reducer: Option<crate::EvidenceReducer>,
}

impl ContextOptimizer {
    pub(super) fn projection(&self) -> crate::core::memory::archive::Projection {
        use crate::core::memory::archive::Projection;
        if self.archive.is_some() {
            Projection::Archive
        } else {
            Projection::Messages
        }
    }
    /// Start with no archiver. Use default options for 128 milestones and 64 observations.
    pub fn new(store: impl SpillStore + 'static, options: ContextOptimizerOptions) -> Result<Self, Error> {
        Ok(Self {
            controller: Arc::new(Controller::new(options)?),
            store: Arc::new(store),
            archive: None,
            identify: None,
            reducer: None,
        })
    }

    /// Archive original history before a milestone takes effect. No archive or an error skips the range.
    #[must_use]
    pub fn archive<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(ArchiveRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.archive = Some(Arc::new(move |request| Box::pin(callback(request))));
        self
    }

    /// Offer a summary for the next projection. The journal itself is never changed.
    pub fn complete_milestone(&self, item: ContextMilestone) -> Result<(), Error> {
        self.controller.submit(item)
    }

    /// Prepare a request after application edits. Use a new controller if the first journal message changes.
    pub async fn prepare(
        &self,
        history: &History,
        messages: &[Arc<Message>],
        cancel: Cancel,
    ) -> Result<Vec<Arc<Message>>, Error> {
        let input = ProjectionInput::from_history(history, self.archive.is_some());
        self.project(&input, messages, cancel).await
    }

    pub(super) async fn project(
        &self,
        history: &ProjectionInput,
        messages: &[Arc<Message>],
        cancel: Cancel,
    ) -> Result<Vec<Arc<Message>>, Error> {
        let callback = self.archive.as_ref().map(|f| move |work| f(work));
        self.controller
            .prepare(history, messages, (cancel, callback, self))
            .await
    }

    /// Read saved text from the same store. This tool does not automatically truncate tool results.
    pub fn retrieval_tool(&self) -> ReadSpillTool {
        ReadSpillTool::new(self.store.clone())
    }

    /// Return cumulative counts for the lifetime of the controller.
    pub fn metrics(&self) -> ContextOptimizationMetrics {
        self.controller.metrics()
    }

    /// Cancel pending callbacks and clear the optimizer. The journal and metrics remain available.
    pub fn dispose(&self) {
        self.controller.dispose();
    }
}
