//! Factory work is a continuation of admission. Only the owner of its setup id may start a worker.
use super::super::worker_setup::{Outcome, SetupId};
use super::{Batch, Definition, Error, Member, Moment, RequestSettings, Team, batch};
use crate::run_engine::agent::{Cancel, Tool};
use crate::team::teardown::settle;
use std::{collections::HashMap, sync::Arc, time::Duration};

/// Fully resolved task passed to a worker factory. Its identity is fixed at admission.
pub type WorkerRequest = crate::run_engine::session::managed_request::Resolved;
/// One time limit for definition and worker session options combined. Defaults to thirty seconds.
pub const DEFAULT_SPAWN_SETUP_TIMEOUT_MS: u32 = 30_000;

/// The resources selected for a new worker. A missing options layer preserves the preceding one.
pub enum WorkerBinding<T> {
    /// Keep the team's existing worker resources, including all tool grants.
    Template,
    /// Keep the template's provider and hooks, replace its tools (possibly with none).
    Overlay(Vec<Arc<dyn Tool>>),
    /// Prepare the factory session with its own tools by default.
    Supplied(T, Option<Vec<Arc<dyn Tool>>>),
}

impl<T> WorkerBinding<T> {
    /// Per-worker options take precedence over common session tools, then over the definition's tools.
    pub fn select(
        supplied: Option<T>,
        defaults: Option<&[Arc<dyn Tool>]>,
        overrides: Option<Vec<Arc<dyn Tool>>>,
    ) -> Self {
        let tools = overrides.or_else(|| defaults.map(<[_]>::to_vec));
        match (supplied, tools) {
            (Some(builder), tools) => Self::Supplied(builder, tools),
            (None, Some(tools)) => Self::Overlay(tools),
            (None, None) => Self::Template,
        }
    }
}

/// Application callbacks registered when opening a team. Neither is needed for template workers.
#[derive(Clone, Copy, Default)]
pub struct WorkerFactories {
    /// A shared tools override also requires a binding, even without any callbacks.
    pub tools: bool,
    /// Build a definition for every eligible worker.
    pub definition: bool,
    /// Resolve worker session options after definition selection.
    pub session: bool,
}

impl WorkerFactories {
    /// Whether admission must wait for application resources.
    pub fn enabled(self) -> bool {
        self.definition || self.session || self.tools
    }
}

pub(super) struct Configured {
    pub(super) settings: RequestSettings,
    pub(super) source: Option<String>,
    custom: bool,
}

/// Run the two application callbacks outside the roster lock under a single deadline.
pub struct WorkerSetup {
    member: Member,
    id: SetupId,
    request: WorkerRequest,
    callbacks: WorkerFactories,
    /// Maximum combined setup time. The default is thirty seconds.
    pub timeout: Duration,
}

/// A result correlated to the reservation, including expiry or a failed callback.
pub struct WorkerReceipt<T> {
    member: Member,
    id: SetupId,
    answer: Outcome<T>,
    original: Option<Error>,
}

impl WorkerSetup {
    /// Ask for an optional definition, then session settings. Missing callbacks use the host's default resources.
    pub async fn execute<T: Default, U, D, S>(
        self,
        (definition, session): (impl FnOnce(WorkerRequest) -> D, impl FnOnce(WorkerRequest, T) -> S),
        bind: impl FnOnce(T) -> Result<U, Error>,
        (cancel, deadline): (&Cancel, impl Future<Output = ()>),
    ) -> WorkerReceipt<U>
    where
        D: Future<Output = Result<T, Error>>,
        S: Future<Output = Result<T, Error>>,
    {
        let work = async {
            let base = if self.callbacks.definition {
                definition(self.request.clone()).await?
            } else {
                T::default()
            };
            let prepared = if self.callbacks.session {
                session(self.request, base).await?
            } else {
                base
            };
            bind(prepared)
        };
        let timed = settle(work, deadline);
        let mut original = None;
        let answer = match settle(cancel.cancelled(), timed).await {
            Ok(reason) => {
                original = Some(Error::Cancelled {
                    reason: reason.to_owned(),
                });
                Outcome::Failed(reason.to_owned())
            }
            Err(Err(())) => Outcome::Expired,
            Err(Ok(Ok(session))) => Outcome::Ready(session),
            Err(Ok(Err(error))) => {
                let message = error.to_string();
                original = Some(error);
                Outcome::Failed(message)
            }
        };
        WorkerReceipt {
            member: self.member,
            id: self.id,
            answer,
            original,
        }
    }
}

/// Work released by one setup, including callers that were waiting for admission to finish.
pub struct WorkerAdmission<P> {
    /// Receipts for pending callers and all newly runnable workers.
    pub batch: Batch,
    /// A supplied port, no port for the template, or the reason this worker could not start.
    pub port: Result<Option<P>, Error>,
}

impl Member {
    /// Key for resources shared by all generations of the same admitted session.
    pub fn session(self) -> Self {
        Self(self.0, Default::default())
    }
}

/// Ownership of the next ready turn. No setup is needed by default.
pub enum WorkerStart {
    /// Use the installed session.
    Ready,
    /// The current setup still owns the session. A later wake must not replace it.
    Held,
    /// Run the factory once and return its receipt.
    Prepare(Box<WorkerSetup>),
}

impl Team {
    /// Reserve setup only when no earlier admission is still preparing this session.
    /// Pass false when there is no outstanding factory for the member.
    pub fn admit_worker(&mut self, member: Member, held: bool, now: Moment) -> Result<WorkerStart, Error> {
        if crate::team::coordination::leases::preserve_setup(false, || Ok::<_, Error>(held))? {
            return Ok(WorkerStart::Held);
        }
        Ok(match self.worker_setup(member, now)? {
            Some(request) => WorkerStart::Prepare(Box::new(request)),
            None => WorkerStart::Ready,
        })
    }

    pub(super) fn custom_definition(&self, member: Member) -> bool {
        self.configured.get(&member.0).is_some_and(|entry| entry.custom)
    }

    /// A pre-cancelled spawn must not reserve a worker name or invoke either factory.
    pub fn spawn_with_cancel(
        &mut self,
        task: super::Task,
        now: Moment,
        cancel: &Cancel,
    ) -> Result<(Member, Batch), Error> {
        if let Some(reason) = cancel.reason() {
            return Err(Error::Cancelled {
                reason: reason.to_owned(),
            });
        }
        self.spawn(task, now)
    }

    /// Return pending setup work for a new worker, never for subsequent messages to that member.
    fn worker_setup(&mut self, member: Member, now: Moment) -> Result<Option<WorkerSetup>, Error> {
        if member == Member::lead() || !self.factories.enabled() || self.configured.contains_key(&member.0) {
            return Ok(None);
        }
        self.check(member)?;
        let (id, request, limit) = self.state.reserve_factory(member.0, now.into())?;
        Ok(Some(WorkerSetup {
            member,
            id,
            request,
            callbacks: self.factories,
            timeout: Duration::from_millis(u64::from(limit.unwrap_or(DEFAULT_SPAWN_SETUP_TIMEOUT_MS))),
        }))
    }

    /// Commit the actual definition, grants, callbacks and conversation before unblocking the sender.
    pub fn receive_worker<P: AsRef<Definition>>(
        &mut self,
        receipt: WorkerReceipt<(Option<P>, Option<String>)>,
        now: Moment,
    ) -> Result<WorkerAdmission<P>, Error> {
        let WorkerReceipt {
            member,
            id,
            answer,
            original,
        } = receipt;
        let mut port = None;
        let outcome = match answer {
            Outcome::Ready((host, conversation)) => {
                port = host;
                Outcome::Ready((port.as_ref().map(AsRef::as_ref), conversation))
            }
            Outcome::Failed(reason) => Outcome::Failed(reason),
            Outcome::Expired => Outcome::Expired,
            Outcome::Stale => Outcome::Stale,
            Outcome::Cancelled => Outcome::Cancelled,
        };
        let (result, mut ready) = self.state.receive_factory((member.0, id), &now.into(), outcome)?;
        let port = match result {
            Ok(()) => {
                self.configure_worker(member, port.as_ref().map(AsRef::as_ref));
                ready.push(member.0);
                Ok(port)
            }
            Err(error) => Err(original
                .filter(|cause| cause.to_string() == error.to_string())
                .unwrap_or(error)),
        };
        let batch = self.finish(batch::Output::default(), ready)?;
        Ok(WorkerAdmission { batch, port })
    }

    fn configure_worker(&mut self, member: Member, definition: Option<&Definition>) {
        let settings = definition.map_or(self.worker_settings, RequestSettings::from);
        let source = match definition {
            Some(agent) => crate::run_engine::session::lifecycle::instruction_id(&agent.id, agent.instructions.len())
                .map(str::to_owned),
            None => self.hook_sources.1.clone(),
        };
        self.configured.insert(
            member.0,
            Configured {
                settings,
                source,
                custom: definition.is_some(),
            },
        );
    }
}

impl Definition {
    /// Replace a worker's callable tools while retaining any programs at the end of the catalog.
    /// The last implementation wins at the first occurrence of each name. Empty removes all application tools.
    /// Source grants follow tool identity. A replacement of the same name cannot acquire them.
    pub fn worker_tools(
        &mut self,
        tools: Vec<Arc<dyn Tool>>,
        previous: &HashMap<String, Arc<dyn Tool>>,
    ) -> HashMap<String, Arc<dyn Tool>> {
        let named = tools.into_iter().map(|tool| {
            let schema = tool.schema();
            (schema.name.clone(), (schema, tool))
        });
        let mut implementations = HashMap::new();
        let catalog = crate::team::factory::worker_tools(named, String::eq)
            .into_iter()
            .map(|(schema, tool)| {
                let budget = tool.budget();
                implementations.insert(schema.name.clone(), tool);
                (schema, budget)
            });
        let programs = self.programs.iter().map(|p| p.schema()).collect::<Vec<_>>();
        self.catalog(catalog.chain(programs.into_iter().map(|schema| (schema, Default::default()))));
        self.tool_sources.retain(|name, _| {
            previous
                .get(name)
                .zip(implementations.get(name))
                .is_some_and(|(old, new)| Arc::ptr_eq(old, new))
        });
        self.tool_outputs = implementations
            .iter()
            .filter_map(|(name, tool)| tool.output_schema().map(|schema| (name.clone(), schema)))
            .collect();
        implementations
    }
}
