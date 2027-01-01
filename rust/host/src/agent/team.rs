//! A Tokio host for the resident team. The coordinator owns the roster,
//! inboxes, permissions, model controls, reporting and worker lifetimes.
pub use crate::core::team::coordination::WaitReservation;
mod board;
mod channels;
pub use board::CollaborationBoard;
pub use resident::DEFAULT_WORKER_CLOSE_TIMEOUT_MS;
pub use resident::{
    CollaborationBoardSnapshot, CollaborationTask, CollaborationTaskStatus, CollaborationTaskView,
    CreateCollaborationTask, TaskFilter, UpdateCollaborationTask,
};
mod defined;
pub use crate::core::team::features::MANAGED_TEAM_FEATURES;
pub use defined::{
    AgentTeam, AgentTeamBuilder, AgentTeamDefinition, AgentTeamRun, AgentTeamSession, AgentTeamSubscription,
    DefinedAgentTeam, DefinedAgentTeamMember, PendingStart, PortFuture, SessionDefinition, TeamAttachment, TeamInput,
    TeamInvocation, TeamMemberAttachmentOptions, TeamPort, TeamSessionPort,
};
pub use resident::{AgentMemberOutcome, AgentMemberOutcomeKind, AgentTeamAddress, AgentTeamOptions};
mod control;
mod driver;
mod links;
mod observation;
mod store;
pub use channels::MessageBoard;
pub use links::{
    LinkAgentOptions, LinkedAgent, LinkedAgentResult, LinkedAgentResultKind, LinkedAgentSendInput,
    LinkedAgentTransport, SendMessageOptions,
};
pub use resident::{
    BoardChannels, BoardPost, BoardSubscription, ChannelAccess, ListPosts, ManagedBoardChannel,
    ManagedMessageBoardOptions, PostList, PostPage, PostPreview, Posted, ReadPost, SubscriptionState,
};
pub use resident::{LinkedAgentMember, LinkedAgentOutcome};
mod progress;
pub use observation::TeamSubscription;
pub use resident::{
    AgentTeamEvent, AgentTeamMember, AgentTeamMemberStatus, RuntimeAgentTeamEvent, TeamOperationFailure,
    TeamProgressEvent, TeamProgressHostStopReason, TeamProgressMember, TeamProgressOptions, TeamProgressPhase,
    TeamProgressSchedule, TeamProgressState, TeamProgressStopReason,
};
mod factory;
mod result;
mod task;
use super::{Resources, SessionBuilder, cancellation::Signals, work::Work};
use crate::{Cancel, Error, Report, Response, core::run_engine::resident};
use driver::{Driver, Port};
pub use factory::WorkerSession;
use resident::Member;
pub use resident::{DEFAULT_SPAWN_SETUP_TIMEOUT_MS, WorkerRequest};
pub use resident::{
    DELEGATION_STRATEGY, MANAGED_DELEGATION_RUNTIME, build_delegation_strategy, managed_agent_role_presets,
};
use std::sync::Arc;
use tokio::sync::Mutex;

pub use crate::core::run_engine::agent::TeamError;
pub use resident::{
    ActivationSource, NoticeRoute, OperationStatus, RunUsageReport, SpawnRejection, TeamActivation, TeamMemberSnapshot,
    TeamMemberStatus, TeamRole, TeamSettlementStatus, TeamSettlementUsage, TeamSnapshot, TeamTimelineData,
    TeamTimelineEvent, UsageCoverage, YieldReason,
};
pub use resident::{
    AgentMessage, AgentMessageRecord, CollaborationOptions, DEFAULT_MIN_WAIT_TIMEOUT_MS, DelegationMode, Delivery,
    Limits, MailboxOptions, MailboxOverflow, ManagedMemoryEntry, ManagedMemoryKind, ManagedMemoryNote, MemberUsage,
    ModelToolSurface, RoleMemory, SendAgentMessageResult, SpawnContext, SpawnFork, Task, TeamMemoryOptions,
    TeamOptions, TeamStoreOptions, TeamUsage, TeamWakeReason, WorkerRole, WorkerTeamTools, WriteScopePolicy,
};
pub use result::Worker;

/// A team with one lead and a reusable worker template.
/// A failed worker returns its own error and leaves the lead running.
/// Dropping this owner stops its work without waiting. Use [Team::close] to await teardown.
///
/// The lead can request workers using the managed tools in its model input.
/// Use [Team::spawn] to delegate explicitly. Each worker owns an independent
/// session. [Worker::result] does not borrow the team lock while waiting.
///
/// ```
/// use ai_agent_sdk::{Agent, Chunk, Error, Finish, ModelRequest, Team, model_stream, team::Task};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Error> {
/// let agent = Agent::builder("reader").model("local", "gpt-6-luna").build()?;
/// let session = || agent.session().model_provider("local", |_: ModelRequest| {
///     model_stream([Chunk::text_end(0, "checked"), Chunk::usage(5, 2), Chunk::Finish(Finish::Stop)])
/// });
/// let team = Team::builder(session(), session()).open()?;
/// let worker = team.spawn(Task {
///     name: "review".into(),
///     task: "Check the plan".into(),
///     ..Task::default()
/// }).await?;
/// let answer = worker.result().await?;
/// assert_eq!(answer.text, "checked");
/// team.close().await?;
/// assert_eq!(team.total_usage().await.usage.total_tokens, Some(7));
/// # Ok(())
/// # }
/// ```
pub struct Team {
    inner: Arc<Mutex<Driver>>,
    stores: Option<Arc<store::Queue>>,
}

/// Resources and admission policy for a new team.
pub struct TeamBuilder {
    id: Option<String>,
    lead: SessionBuilder,
    lead_conversation_id: Option<String>,
    factories: factory::Callbacks,
    worker: Option<SessionBuilder>,
    name: String,
    limits: Limits,
    options: TeamOptions,
    memory: Option<store::Binding>,
    board: Option<store::Binding>,
    listeners: progress::Listeners,
    surface: Option<(String, Vec<Arc<dyn crate::Tool>>)>,
}

impl TeamBuilder {
    /// Set the team id used in every delivery. Defaults to a random identifier.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Set the address other members use to message the lead.
    pub fn lead_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// Set the simultaneous, queued and retained worker limits.
    pub fn limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Set delegation, role and progress policies. Default teams have no named roles.
    pub fn options(mut self, options: TeamOptions) -> Self {
        self.options = options;
        self
    }

    /// Supply the team prompt and team controls of legacy workers. Defaults to the coordinator's own tools.
    pub fn worker_surface(
        mut self,
        prompt: impl Into<String>,
        tools: impl IntoIterator<Item = Arc<dyn crate::Tool>>,
    ) -> Self {
        self.surface = Some((prompt.into(), tools.into_iter().collect()));
        self
    }

    /// Validate the definitions and attach this team to the current Tokio runtime.
    pub fn open(self) -> Result<Team, Error> {
        self.listeners.check()?;
        let lead = Port::new(self.lead)?;
        let generated = self.worker.is_none();
        let worker = self.worker.map(Port::new).transpose()?.unwrap_or_else(|| lead.clone());
        let address = self.name.clone();
        let (memory_store, memory) = self.memory.unzip();
        let (board_store, board) = self.board.unzip();
        let stores = store::Queue::open(memory, board);
        let settings = resident::Settings {
            factories: self.factories.profile(),
            lead_conversation_id: self.lead_conversation_id,
            board_store,
            memory_store,
            id: self.id.map_or_else(|| lead.host.identity::<16>(), Ok)?,
            seed: lead.host.identity::<16>()?,
            lead: self.name,
            generated,
            limits: self.limits,
            options: self.options,
        };
        let mut core = resident::Team::open((&lead.definition, &worker.definition), settings, lead.host.clock.now())?;
        if let Some((prompt, tools)) = self.surface {
            core.worker_surface(prompt, tools)?;
        }
        Ok(Team {
            inner: Driver::open(
                core,
                lead,
                (worker, self.factories),
                (address, self.listeners, stores.clone()),
            )?,
            stores,
        })
    }
}

impl Driver {
    fn check(&self) -> Result<(), Error> {
        if self.closed {
            return Err(Error::Team(TeamError::Closed));
        }
        Ok(())
    }
}

impl Port {
    fn new(builder: SessionBuilder) -> Result<Self, Error> {
        let super::Prepared {
            resources: host,
            definition,
            store,
        } = builder.prepare()?;
        if store.is_some() {
            return Err(Error::config("team members require independent memory stores"));
        }
        Ok(Self {
            host: Arc::new(host),
            overrides: None,
            definition,
        })
    }
}

impl Team {
    /// Choose sessions with their own providers and tools. Builders from [crate::Runtime::session]
    /// retain the runtime's admission, accounting and observation for every member run.
    pub fn builder(lead: SessionBuilder, worker: SessionBuilder) -> TeamBuilder {
        TeamBuilder {
            worker: Some(worker),
            ..Self::from_lead(lead)
        }
    }

    /// Use the lead's providers, handlers and tools for each generated worker.
    /// The coordinator filters inherited tools by the worker's role and the lead-only list.
    /// For a separate set of resources or an optimizer per session use [Self::builder].
    pub fn from_lead(lead: SessionBuilder) -> TeamBuilder {
        TeamBuilder {
            id: None,
            lead,
            worker: None,
            lead_conversation_id: None,
            factories: Default::default(),
            name: "lead".into(),
            limits: Limits::default(),
            options: TeamOptions::default(),
            memory: None,
            board: None,
            listeners: progress::Listeners::default(),
            surface: None,
        }
    }

    /// Reserve a worker and start any work released by its admission.
    pub async fn spawn(&self, task: Task) -> Result<Worker, Error> {
        self.spawn_with_cancel(task, Cancel::new()).await
    }

    /// Send a message to a busy member or wake one that has completed.
    pub async fn send(
        &self,
        addresses: (&str, &str),
        message: impl Into<String>,
        delivery: Delivery,
    ) -> Result<(), Error> {
        self.send_message(addresses, AgentMessage::Text(message.into()), delivery)
            .await
            .map(|_| ())
    }

    /// Deliver text or a list of content blocks. Returns the acceptance receipt before a woken worker finishes.
    pub async fn send_message(
        &self,
        addresses: (&str, &str),
        message: impl Into<AgentMessage>,
        delivery: Delivery,
    ) -> Result<SendAgentMessageResult, Error> {
        self.send_message_with_options(
            addresses,
            message,
            SendMessageOptions {
                delivery,
                cancel: Cancel::new(),
            },
        )
        .await
    }

    /// Read team memory in insertion order. Returns an error if memory was not enabled.
    pub async fn memory(&self) -> Result<Vec<ManagedMemoryEntry>, Error> {
        self.open_stores(None).await?;
        self.inner.lock().await.core.memory()
    }

    /// Ask the application to consolidate a snapshot, then apply its note to the current shared memory.
    /// No team lock is held during the callback. A cancelled callback contributes nothing.
    pub async fn consolidate_memory<F, Fut>(&self, review: F) -> Result<(), Error>
    where
        F: FnOnce(Vec<ManagedMemoryEntry>) -> Fut,
        Fut: std::future::Future<Output = Result<ManagedMemoryNote, Error>>,
    {
        let note = review(self.memory().await?).await?;
        self.write_note(note).await
    }

    /// Snapshot retained local messages in delivery order, including quiet messages and settlements.
    pub async fn messages(&self) -> Vec<AgentMessageRecord> {
        self.inner.lock().await.core.messages()
    }

    /// Resolve the current generation for a local worker.
    pub async fn worker(&self, name: &str) -> Option<Worker> {
        let mut owner = self.inner.lock().await;
        let member = owner.core.member(name).filter(|member| *member != Member::lead())?;
        Some(owner.handle(member, name.into()))
    }

    /// Model usage by member across completed runs, including retained closed members.
    pub async fn usage(&self) -> Vec<MemberUsage> {
        self.inner.lock().await.core.usage()
    }

    /// Usage across the lead and all workers, including failed and cancelled runs.
    /// The final counters remain available after [Team::close].
    pub async fn total_usage(&self) -> TeamUsage {
        self.inner.lock().await.core.total_usage()
    }

    /// Retained workers in admission order.
    pub async fn workers(&self) -> Vec<Worker> {
        let mut owner = self.inner.lock().await;
        let members = owner
            .core
            .members()
            .filter(|(id, _)| *id != Member::lead())
            .map(|(id, name)| (id, name.to_owned()))
            .collect::<Vec<_>>();
        members.into_iter().map(|(id, name)| owner.handle(id, name)).collect()
    }

    /// Ask the lead to perform a task, including model-directed delegation.
    pub async fn run(&self, prompt: impl Into<String>) -> Result<Response, Error> {
        self.run_with_cancel(prompt, Cancel::new()).await
    }

    /// A cancellation reaches a waiting lead and its outstanding delegated work.
    pub async fn run_with_cancel(&self, prompt: impl Into<String>, cancel: Cancel) -> Result<Response, Error> {
        self.open_stores(Some(&cancel)).await?;
        let lead = {
            let mut owner = self.inner.lock().await;
            let batch = owner.start(Member::lead(), Some(prompt.into()), Some(cancel))?;
            let lead = owner.handle(Member::lead(), String::new());
            owner.drive(batch).await?;
            lead
        };
        lead.result().await
    }

    /// Close a worker and release its slot after cancellation has been observed.
    ///
    /// Close holds the team lock and signals the worker before joining its task.
    /// The task polls cancellation independently of the tool and gives it priority.
    /// A tool awaiting this lock in [Team::send] drops its pending send on cancellation.
    /// It cannot keep close waiting for the lock or deliver mail after close returns.
    pub async fn close_worker(&self, worker: &Worker) -> Result<(), Error> {
        self.release_worker(worker, false).await
    }
}

fn needs_template(effect: &crate::core::run_engine::Effect) -> bool {
    use crate::core::run_engine::Effect;
    matches!(effect, Effect::Model { .. } | Effect::Maintain { .. })
}
