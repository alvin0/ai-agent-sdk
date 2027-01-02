//! Callers own callbacks. The engine chooses when to invoke them and admits snapshots in order.
use super::{AgentBuilder, Resources, SessionBuilder, work::Work};
use crate::core::run_engine::{
    Completion, Effect,
    agent::sources::{
        TOOL_SOURCE_API_VERSION, TOOL_SOURCE_KIND, acquire_snapshot, validate_source_id, validate_source_names,
    },
};
use crate::{Cancel, Error, ToolCatalog, ToolCatalogSnapshot, ToolSourceSnapshot, observability::Logger};
use std::sync::Arc;

/// Context of a single synchronous catalog read.
pub struct ToolSourceSnapshotOptions {
    /// Invocation cancellation. Cancelled reads should release all handles promptly.
    pub signal: Cancel,
    /// Runtime logger. Defaults to a silent logger.
    pub logger: Logger,
}

type Snapshot = dyn Fn(ToolSourceSnapshotOptions) -> Result<ToolCatalogSnapshot, Error> + Send + Sync;

/// A synchronous source of tools, captured once before each admitted run.
#[derive(Clone)]
pub struct ToolSource {
    id: String,
    snapshot: Arc<Snapshot>,
}

impl ToolSource {
    /// Bind the snapshot callback to a nonempty source identifier.
    pub fn new(
        id: impl Into<String>,
        snapshot: impl Fn(ToolSourceSnapshotOptions) -> Result<ToolCatalogSnapshot, Error> + Send + Sync + 'static,
    ) -> Result<Self, Error> {
        let id = id.into();
        validate_source_id(&id)?;
        Ok(Self {
            id,
            snapshot: Arc::new(snapshot),
        })
    }

    /// API marker shared by all sources.
    pub fn api_version(&self) -> u32 {
        TOOL_SOURCE_API_VERSION
    }
    /// Fixed source discriminator.
    pub fn kind(&self) -> &'static str {
        TOOL_SOURCE_KIND
    }
    /// Public identity used by program grants and terminal reports.
    pub fn id(&self) -> &str {
        &self.id
    }
    /// Read one revision without installing it into a session.
    pub fn snapshot(&self, options: ToolSourceSnapshotOptions) -> Result<ToolCatalogSnapshot, Error> {
        (self.snapshot)(options)
    }
}

pub(super) fn validate(sources: &[ToolSource]) -> Result<(), Error> {
    validate_source_names(sources.iter().map(ToolSource::id))
}

impl AgentBuilder {
    /// Set default tool sources in snapshot order. Empty by default.
    pub fn tool_sources(mut self, sources: impl IntoIterator<Item = ToolSource>) -> Self {
        self.sources = sources.into_iter().collect();
        self
    }
}

impl SessionBuilder {
    /// Append session-local sources after the agent's sources. Empty by default.
    pub fn tool_sources(mut self, sources: impl IntoIterator<Item = ToolSource>) -> Self {
        self.agent.sources = self.agent.sources.iter().cloned().chain(sources).collect();
        self
    }

    /// Add a live registry view. By default only static and per-run tools are registered.
    pub fn tool_catalog(mut self, catalog: ToolCatalog) -> Self {
        self.catalog = Some(catalog);
        self
    }
}

impl Resources {
    fn snapshots(&self, signal: Cancel) -> impl Iterator<Item = Result<ToolSourceSnapshot, Error>> {
        self.sources.iter().map(move |source| {
            let logger = self
                .owner
                .as_ref()
                .and_then(|owner| owner.logger.clone())
                .map(|logger| logger.field("toolSourceId", source.id()))
                .unwrap_or_default();
            let options = ToolSourceSnapshotOptions {
                signal: signal.clone(),
                logger,
            };
            let result = acquire_snapshot(&signal, || source.snapshot(options))?;
            Ok(ToolSourceSnapshot::new(source.id(), result.revision).tools(result.tools))
        })
    }
}

impl Work {
    pub(super) fn capture(&mut self, host: &Resources, effect: Effect, cancel: Cancel) -> Result<Completion, Error> {
        let template = self.template.get_or_insert_with(|| host.requests.clone());
        match effect {
            Effect::PrepareToolSources { id } => {
                Ok(template.prepare_sources(id, (&host.tools, &mut self.tools.overrides), host.snapshots(cancel)))
            }
            Effect::CaptureModelCatalog { id, .. } => {
                template.capture_catalog(id, &host.tools, &mut self.tools.overrides)
            }
            _ => Err(Error::host("unexpected catalog effect")),
        }
    }
}
