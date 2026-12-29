//! A Tokio host for the resident team. The coordinator owns the roster,
//! inboxes, permissions, model controls, reporting and worker lifetimes.
mod driver;
mod result;
mod task;
use super::{Resources, SessionBuilder, cancellation::Signals, work::Work};
use crate::{Cancel, Error, Report, Response, core::run_engine::resident};
use driver::{Driver, Port};
use resident::Member;
use std::sync::Arc;
use tokio::sync::Mutex;

pub use crate::core::run_engine::agent::TeamError;
pub use resident::{Delivery, Limits, MemberUsage, Task, TeamUsage};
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
}

/// Resources and admission policy for a new team.
pub struct TeamBuilder {
    lead: SessionBuilder,
    worker: SessionBuilder,
    name: String,
    limits: Limits,
}

impl TeamBuilder {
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

    /// Validate the definitions and attach this team to the current Tokio runtime.
    pub fn open(self) -> Result<Team, Error> {
        let lead = Port::new(self.lead)?;
        let worker = Port::new(self.worker)?;
        let address = self.name.clone();
        let settings = resident::Settings {
            id: lead.host.identity::<16>()?,
            seed: lead.host.identity::<16>()?,
            lead: self.name,
            limits: self.limits,
        };
        let core = resident::Team::open((&lead.definition, &worker.definition), settings, lead.host.clock.now())?;
        Ok(Team {
            inner: Driver::open(core, lead, worker, address)?,
        })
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
            definition,
        })
    }
}

impl Team {
    /// Choose sessions with their own providers and tools. Builders from [crate::Runtime::session]
    /// retain the runtime's admission, accounting and observation for every member run.
    pub fn builder(lead: SessionBuilder, worker: SessionBuilder) -> TeamBuilder {
        TeamBuilder {
            lead,
            worker,
            name: "lead".into(),
            limits: Limits::default(),
        }
    }

    /// Reserve a worker and start any work released by its admission.
    pub async fn spawn(&self, task: Task) -> Result<Worker, Error> {
        let mut owner = self.inner.lock().await;
        owner.admit_worker()?;
        let name = task.name.clone();
        let now = owner.now();
        let (member, batch) = owner.core.spawn(task, now)?;
        let worker = owner.handle(member, name);
        owner.drive(batch).await?;
        Ok(worker)
    }

    /// Send a message to a busy member or wake one that has completed.
    pub async fn send(
        &self,
        addresses: (&str, &str),
        message: impl Into<String>,
        delivery: Delivery,
    ) -> Result<(), Error> {
        let mut owner = self.inner.lock().await;
        owner.check()?;
        let now = owner.now();
        let batch = owner.core.send(addresses, message.into(), (delivery, now))?;
        owner.drive(batch).await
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
        let lead = {
            let mut owner = self.inner.lock().await;
            let batch = owner.start(Member::lead(), prompt.into(), Some(cancel))?;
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
        self.inner.lock().await.close_worker(worker).await
    }

    /// Stop new work, cancel pending operations and wait for their teardown.
    pub async fn close(&self) -> Result<(), Error> {
        self.inner.lock().await.close().await
    }
}
