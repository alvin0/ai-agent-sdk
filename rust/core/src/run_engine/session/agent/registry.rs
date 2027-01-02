//! Live views use immutable generations. A request may pin one generation for both schemas and dispatch.
use super::{Error, Tool, ToolSchema};
use crate::{run_engine::ToolMode, tool::registry};
use std::sync::{Arc, Mutex, Weak};

/// Filter a registry by name. With no lists every registration is visible, including later additions.
#[derive(Default, Clone)]
pub struct ToolFilter {
    /// None includes future registrations. An empty list permits nothing.
    pub allow: Option<Vec<String>>,
    /// Names to remove, even when allowed.
    pub deny: Vec<String>,
}

impl ToolFilter {
    fn exposes(&self, name: &str) -> bool {
        let contains = |items: &[String]| items.iter().any(|s| s == name);
        registry::exposed(contains(&self.deny), self.allow.as_deref().map(contains))
    }
}

struct Registered {
    tool: Arc<dyn Tool>,
    schema: ToolSchema,
    registration: Arc<()>,
}
type Version = Arc<[Arc<Registered>]>;
type Shared = Arc<Mutex<Version>>;

/// Live catalog of callable tools. Clones share changes. Starts empty.
#[derive(Clone, Default)]
pub struct ToolRegistry(ToolCatalog);

impl std::ops::Deref for ToolRegistry {
    type Target = ToolCatalog;
    fn deref(&self) -> &ToolCatalog {
        &self.0
    }
}

/// Explicit removal of a batch. Dropping this token leaves the tools registered.
pub struct ToolRegistrationHandle {
    owner: Weak<Mutex<Version>>,
    registration: Arc<()>,
}

impl ToolRegistrationHandle {
    /// Withdraw this exact registration. Safe to repeat, even after reusing the names.
    pub fn remove(&self) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let mut state = owner.lock().unwrap_or_else(|e| e.into_inner());
        let retain = |t: &&Arc<Registered>| !Arc::ptr_eq(&t.registration, &self.registration);
        let next = Version::from_iter(state.iter().filter(retain).cloned());
        if next.len() != state.len() {
            let prior = std::mem::replace(&mut *state, next);
            drop(state);
            drop(prior);
        }
    }
}

/// A read-only live projection or a pinned view of one generation.
#[derive(Clone, Default)]
pub struct ToolCatalog {
    source: Shared,
    filter: Arc<ToolFilter>,
}

impl ToolRegistry {
    /// Create an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register one callable tool. A duplicate never displaces an existing registration.
    pub fn register(&self, tool: impl Tool + 'static) -> Result<ToolRegistrationHandle, Error> {
        let entry: Arc<dyn Tool> = Arc::new(tool);
        self.register_all([entry])
    }

    /// Install an entire batch atomically. Schemas are captured before acquiring the publication lock.
    pub fn register_all(
        &self,
        tools: impl IntoIterator<Item = Arc<dyn Tool>>,
    ) -> Result<ToolRegistrationHandle, Error> {
        let registration = Arc::new(());
        let rows = tools
            .into_iter()
            .map(|tool| {
                Arc::new(Registered {
                    schema: tool.schema(),
                    tool,
                    registration: registration.clone(),
                })
            })
            .collect::<Vec<_>>();
        let mut current = self.source.lock().unwrap_or_else(|e| e.into_inner());
        let names = current
            .iter()
            .map(|t| t.schema.name.as_str())
            .collect::<std::collections::HashSet<_>>();
        registry::admit(rows.iter().map(|entry| {
            let t = &entry.schema;
            registry::Entry(
                t.name.clone(),
                !t.description.is_empty(),
                t.parameters.is_object(),
                true,
                t.timeout.map(|d| d.as_secs_f64() * 1000.0),
                names.contains(t.name.as_str()),
            )
        }))
        .map_err(|(code, message)| Error::Tool {
            code: code.into(),
            message,
        })?;
        *current = Version::from_iter(current.iter().chain(&rows).cloned());
        Ok(ToolRegistrationHandle {
            owner: Arc::downgrade(&self.source),
            registration,
        })
    }

    /// Live view of every registration. Empty until a tool is registered.
    pub fn catalog(&self) -> ToolCatalog {
        self.0.clone()
    }

    /// Validate both lists against one generation. Unknown names are errors, even in the deny list.
    pub fn view(&self, filter: ToolFilter) -> Result<ToolCatalog, Error> {
        let snapshot = self.source.lock().unwrap_or_else(|e| e.into_inner()).clone();
        registry::check_filter(
            filter.allow.iter().flatten().chain(&filter.deny),
            |name| Ok(snapshot.iter().any(|t| &t.schema.name == *name)),
            |error, name| Error::Tool {
                code: error.code().into(),
                message: error.message(name),
            },
        )?;
        Ok(ToolCatalog {
            source: self.source.clone(),
            filter: Arc::new(filter),
        })
    }
}

impl ToolCatalog {
    pub(super) fn changed(&self, pinned: &Self) -> bool {
        !Arc::ptr_eq(&self.snapshot(), &pinned.snapshot())
    }

    pub(super) fn entries(&self) -> impl Iterator<Item = (ToolSchema, Arc<dyn Tool>)> + '_ {
        let snapshot = self.snapshot();
        (0..snapshot.len()).filter_map(move |i| {
            let e = snapshot.get(i)?;
            self.filter
                .exposes(&e.schema.name)
                .then(|| (e.schema.clone(), e.tool.clone()))
        })
    }

    fn snapshot(&self) -> Version {
        self.source.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Pin the current schemas and callable handles. Later changes do not affect the returned catalog.
    pub fn for_request(&self) -> Self {
        Self {
            source: Arc::new(Mutex::new(self.snapshot())),
            filter: self.filter.clone(),
        }
    }

    /// Return a callable only if it is currently visible.
    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        if !self.filter.exposes(name) {
            return None;
        }
        self.snapshot()
            .iter()
            .find(|entry| entry.schema.name == name)
            .map(|e| e.tool.clone())
    }

    /// Whether this view currently exposes the name.
    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Visible tool names, in registration order.
    pub fn names(&self) -> Vec<String> {
        self.snapshot()
            .iter()
            .filter(|e| self.filter.exposes(&e.schema.name))
            .map(|e| e.schema.name.clone())
            .collect()
    }

    /// Visible public schemas, without implementation handles.
    pub fn schemas(&self) -> Vec<ToolSchema> {
        self.snapshot()
            .iter()
            .filter(|e| self.filter.exposes(&e.schema.name))
            .map(|e| e.schema.clone())
            .collect()
    }

    /// Evaluate declared concurrency for the arguments. Unknown tools are exclusive.
    pub fn execution_mode(&self, name: &str, args: &serde_json::Value) -> ToolMode {
        self.get(name)
            .map_or(ToolMode::Exclusive, |tool| tool.execution_mode(args))
    }
}
