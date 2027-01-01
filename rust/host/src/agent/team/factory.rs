//! Each factory creates the resources of one worker. The team owns no application futures while locked.
use super::{
    Cancel, Driver, Error, Member, Port, SessionBuilder, Task, Team, TeamBuilder, TeamError, Worker, resident,
};
use crate::{AgentDefinition, Tool};
use resident::{WorkerFactories, WorkerRequest, WorkerSetup};
use std::{
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::Pin,
    sync::Arc,
};
use tokio::{
    sync::oneshot,
    task::JoinHandle,
    time::{Instant, sleep_until},
};

type Reply = Pin<Box<dyn Future<Output = Result<WorkerSession, Error>> + Send>>;
type DefinitionFn = Arc<dyn Fn(WorkerRequest) -> Reply + Send + Sync>;
type SessionFn = Arc<dyn Fn(WorkerRequest, WorkerSession) -> Reply + Send + Sync>;

/// Per-worker session options. By default use the definition factory's session, or the team's template.
#[derive(Default)]
pub struct WorkerSession {
    /// Session from the definition factory. None selects the shared worker template.
    pub builder: Option<SessionBuilder>,
    conversation_id: Option<String>,
    tools: Option<Vec<Arc<dyn Tool>>>,
}

impl WorkerSession {
    /// Replace this worker's session and its resource bindings. Defaults to the factory output.
    pub fn session(mut self, builder: SessionBuilder) -> Self {
        self.builder = Some(builder);
        self
    }

    /// Set this worker's conversation id. Defaults to the id reserved for its task.
    pub fn conversation_id(mut self, id: impl Into<String>) -> Self {
        self.conversation_id = Some(id.into());
        self
    }

    /// Override the session's application tools. An explicit empty list removes them.
    /// A template may override tools without creating another session or provider.
    pub fn tools(mut self, tools: impl IntoIterator<Item = Arc<dyn Tool>>) -> Self {
        self.tools = Some(tools.into_iter().collect());
        self
    }

    fn bind(self, template: Port, defaults: Option<&[Arc<dyn Tool>]>) -> Result<Binding, Error> {
        use resident::WorkerBinding;
        let port = match WorkerBinding::select(self.builder, defaults, self.tools) {
            WorkerBinding::Template => None,
            WorkerBinding::Overlay(tools) => {
                let mut port = template;
                let definition = Arc::make_mut(&mut port.definition);
                port.overrides = Some(Arc::new(definition.worker_tools(tools, &port.host.tools)));
                definition.validate()?;
                definition.check_programs()?;
                Some(port)
            }
            WorkerBinding::Supplied(mut builder, tools) => {
                if let Some(tools) = tools {
                    let definition = Arc::make_mut(&mut builder.agent.definition);
                    builder.agent.tools = Arc::new(definition.worker_tools(tools, &builder.agent.tools));
                }
                Some(Port::new(builder)?)
            }
        };
        Ok((port, self.conversation_id))
    }
}

impl AsRef<AgentDefinition> for Port {
    fn as_ref(&self) -> &AgentDefinition {
        &self.definition
    }
}

#[derive(Clone, Default)]
pub(super) struct Callbacks {
    definition: Option<DefinitionFn>,
    session: Option<SessionFn>,
    tools: Option<Arc<[Arc<dyn Tool>]>>,
}

impl TeamBuilder {
    /// Override the lead conversation id, which otherwise defaults to the team id.
    pub fn lead_conversation_id(mut self, id: impl Into<String>) -> Self {
        self.lead_conversation_id = Some(id.into());
        self
    }

    /// Create a worker's agent and resources from its resolved task. Defaults to the team template.
    /// The returned builder is consumed once. Closing the worker drops any pending factory future.
    pub fn worker_factory<F, Fut>(mut self, create: F) -> Self
    where
        F: Fn(WorkerRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<SessionBuilder, Error>> + Send + 'static,
    {
        self.factories.definition = Some(Arc::new(move |request| {
            let task = create(request);
            Box::pin(async move { Ok(WorkerSession::default().session(task.await?)) })
        }));
        self
    }

    /// Use these tools for template and factory sessions, replacing the agent's tool list.
    /// Without this option workers keep their own tools. Per-worker options take precedence.
    pub fn worker_session_tools(mut self, tools: impl IntoIterator<Item = Arc<dyn Tool>>) -> Self {
        self.factories.tools = Some(tools.into_iter().collect());
        self
    }

    /// Configure each worker after choosing its definition, with the same deadline as the definition factory.
    /// By default the worker keeps all settings of the selected session.
    pub fn worker_session_options_factory<F, Fut>(mut self, configure: F) -> Self
    where
        F: Fn(WorkerRequest, WorkerSession) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<WorkerSession, Error>> + Send + 'static,
    {
        self.factories.session = Some(Arc::new(move |request, session| Box::pin(configure(request, session))));
        self
    }
}

type Binding = (Option<Port>, Option<String>);
type Progress = Result<Option<String>, Error>;
type Receipt = resident::WorkerReceipt<Binding>;

impl Callbacks {
    pub(super) fn profile(&self) -> WorkerFactories {
        WorkerFactories {
            definition: self.definition.is_some(),
            session: self.session.is_some(),
            tools: self.tools.is_some(),
        }
    }

    async fn run(self, plan: WorkerSetup, template: Port, (cancel, at): (Cancel, Instant)) -> Receipt {
        let definition = |request| {
            protected(async {
                let callback = self
                    .definition
                    .as_ref()
                    .ok_or_else(|| Error::host("missing definition factory"))?;
                callback(request).await
            })
        };
        let session = |request, base| {
            protected(async {
                let callback = self
                    .session
                    .as_ref()
                    .ok_or_else(|| Error::host("missing session factory"))?;
                callback(request, base).await
            })
        };
        plan.execute(
            (definition, session),
            |options| {
                catch_unwind(AssertUnwindSafe(|| options.bind(template, self.tools.as_deref())))
                    .map_err(|_| Error::host("worker resources panicked"))?
            },
            (&cancel, sleep_until(at)),
        )
        .await
    }
}

async fn protected<T>(work: impl Future<Output = Result<T, Error>>) -> Result<T, Error> {
    let mut work = std::pin::pin!(work);
    std::future::poll_fn(|cx| {
        catch_unwind(AssertUnwindSafe(|| work.as_mut().poll(cx)))
            .unwrap_or_else(|_| std::task::Poll::Ready(Err(Error::host("worker factory panicked"))))
    })
    .await
}

struct Pending(Option<JoinHandle<()>>);

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(task) = &self.0 {
            task.abort();
        }
    }
}

#[derive(Default)]
pub(super) struct Workers {
    callbacks: Callbacks,
    ports: BTreeMap<Member, Port>,
    pending: BTreeMap<Member, Pending>,
    direct: Option<(Member, Cancel, oneshot::Sender<Progress>)>,
}

impl Workers {
    pub(super) fn held(&self, member: Member) -> bool {
        self.pending.contains_key(&member)
    }
    pub(super) fn preparing_any(&self) -> bool {
        !self.pending.is_empty()
    }
    pub(super) fn new(callbacks: Callbacks) -> Self {
        Self {
            callbacks,
            ..Self::default()
        }
    }
    pub(super) fn enabled(&self) -> bool {
        self.callbacks.profile().enabled()
    }
    pub(super) fn port(&self, member: Member) -> Option<&Port> {
        self.ports.get(&member.session())
    }
    pub(super) fn retire(&mut self, member: Member) {
        self.pending.remove(&member.session());
        self.ports.remove(&member.session());
    }
    pub(super) fn stop(&mut self) {
        self.direct = None;
        for handle in self.pending.values().filter_map(|worker| worker.0.as_ref()) {
            handle.abort();
        }
    }
    pub(super) async fn drain(&mut self) {
        for mut worker in std::mem::take(&mut self.pending).into_values() {
            if let Some(task) = worker.0.take() {
                let _ = task.await;
            }
        }
        self.ports.clear();
    }
}

impl Driver {
    pub(super) fn preparing(&mut self, member: Member) -> Result<bool, Error> {
        if !self.workers.enabled() {
            return Ok(false);
        }
        if self.workers.pending.contains_key(&member.session()) {
            return Ok(true);
        }
        let now = self.now();
        let Some(plan) = self.core.worker_setup(member, now)? else {
            return Ok(false);
        };
        let at = Instant::now() + plan.timeout;
        let owner = self.owner.clone();
        let callbacks = self.workers.callbacks.clone();
        let template = self.worker.clone();
        let direct = self.workers.direct.take_if(|(id, _, _)| *id == member);
        let (cancel, answer) = direct.map_or_else(|| (Cancel::new(), None), |(_, signal, reply)| (signal, Some(reply)));
        let job = tokio::spawn(async move {
            let receipt = callbacks.run(plan, template, (cancel, at)).await;
            let Some(team) = owner.upgrade() else { return };
            let mut driver = team.lock().await;
            let result = driver.admitted(member, receipt).await;
            driver.signal_join();
            if let Some(reply) = answer {
                let _ = reply.send(result);
            }
        });
        self.workers.pending.insert(member.session(), Pending(Some(job)));
        Ok(true)
    }

    async fn admitted(&mut self, member: Member, receipt: Receipt) -> Progress {
        self.check()?;
        let mut job = self
            .workers
            .pending
            .remove(&member.session())
            .ok_or(Error::Team(TeamError::Detached))?;
        job.0.take();
        let now = self.now();
        let issued = self.core.receive_worker(receipt, now)?;
        let result = issued.port.map(|port| {
            if let Some(port) = port {
                self.workers.ports.insert(member.session(), port);
            }
            self.core.conversation_id(member).map(str::to_owned)
        });
        self.drive(issued.batch).await?;
        result
    }
}

impl Team {
    /// Admit a task with cancellation during factory setup. The returned worker has its own lifetime.
    /// Work queued behind another worker waits to construct its session until a slot is available.
    pub async fn spawn_with_cancel(&self, task: Task, cancel: Cancel) -> Result<Worker, Error> {
        self.open_stores(Some(&cancel)).await?;
        let mut owner = self.inner.lock().await;
        owner.admit_worker()?;
        let name = task.name.clone();
        let now = owner.now();
        let opening = owner.core.spawn_with_cancel(task, now, &cancel);
        if opening.is_err() {
            owner.publish();
        }
        let (member, batch) = opening?;
        let mut worker = owner.handle(member, name);
        let wait = (owner.workers.enabled() && batch.ready.contains(&member)).then(|| {
            let (tx, rx) = oneshot::channel();
            owner.workers.direct = Some((member, cancel, tx));
            rx
        });
        let result = owner.drive(batch).await;
        owner.workers.direct = None;
        drop(owner);
        result?;
        if let Some(answer) = wait {
            worker.conversation_id = answer.await.map_err(|_| Error::Team(TeamError::Closed))??;
        }
        Ok(worker)
    }
}
