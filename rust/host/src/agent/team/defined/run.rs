//! Session ownership and wake scheduling. A running task holds shared state but never a strong team handle.
use super::{AgentMessageRecord, Clock, Error, LocalTool, Response, Session, SessionBuilder, TeamSnapshot, resident};
use crate::{Cancel, Moment, agent::clock::System};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
};
use tokio::{
    sync::{Mutex as AsyncMutex, watch},
    time::Instant,
};

pub(super) type Port = Arc<AsyncMutex<Session>>;
type Entry = resident::DefinedMember<(SessionBuilder, resident::Profile, Option<crate::SessionSnapshot>)>;

pub(super) struct Driver {
    closed: tokio::sync::OnceCell<Result<(), Error>>,
    pub(super) shared: Arc<Shared>,
}

pub(in crate::agent::team) struct Shared {
    pub(super) id: String,
    pub(super) control: Option<super::port::Controller>,
    pub(super) observer: Option<super::super::progress::RunListener>,
    pub(super) epoch: Instant,
    clock: System,
    state: Mutex<State>,
    pub(super) stop: Cancel,
    pub(in crate::agent::team) changed: watch::Sender<()>,
}

pub(in crate::agent::team) struct State {
    pub(in crate::agent::team) links: super::super::links::Links,
    pub(in crate::agent::team) core: resident::Connected,
    pub(super) ports: BTreeMap<u32, Port>,
    pub(super) members: BTreeMap<u32, Arc<dyn super::TeamSessionPort>>,
    pub(super) tasks: BTreeMap<u32, Cancel>,
    pub(super) hooks: super::observe::Hooks,
}

impl Driver {
    pub(super) fn new(id: String, builder: super::observe::Configuration) -> Result<Self, Error> {
        let epoch = Instant::now();
        let clock = System::default();
        let mut core = resident::Connected::configured(id.clone(), clock.now(), builder.options)?;
        let observer = builder
            .agent
            .map(|f| super::super::progress::RunListener::connect(f, core.observer_timeout()));
        core.listen(builder.event.is_some());
        Ok(Self {
            closed: Default::default(),
            shared: Arc::new(Shared {
                control: builder.control,
                id,
                observer,
                epoch,
                clock,
                state: Mutex::new(State {
                    core,
                    links: Default::default(),
                    hooks: super::observe::Hooks::new(builder.event),
                    ports: BTreeMap::new(),
                    members: BTreeMap::new(),
                    tasks: BTreeMap::new(),
                }),
                stop: Cancel::new(),
                changed: watch::channel(()).0,
            }),
        })
    }

    pub(super) async fn close(&self) -> Result<(), Error> {
        self.closed.get_or_init(|| self.drain()).await.clone()
    }

    async fn drain(&self) -> Result<(), Error> {
        self.shared.stop();
        let (deadline, ports, links, tasks) = {
            let state = self.shared.state();
            (
                state.core.disposal_deadline(),
                state.ports.values().cloned().collect::<Vec<_>>(),
                state.links.stop(None, resident::Connected::disposal_reason()),
                state.tasks.values().cloned().collect::<Vec<_>>(),
            )
        };
        let wait = async {
            for done in links.into_iter().chain(tasks) {
                done.cancelled().await;
            }
            for port in ports {
                drop(port.lock().await);
            }
        };
        let timeout = tokio::time::sleep(deadline.duration());
        let settled = deadline.wait(wait, timeout).await;
        let members = {
            let mut state = self.shared.state();
            state.ports.clear();
            state.tasks.clear();
            state.links = Default::default();
            state.core.disposed();
            std::mem::take(&mut state.members)
        };
        drop(members);
        self.shared.publish();
        settled.map(drop)
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.shared.stop();
    }
}

impl Shared {
    fn stop(&self) {
        if self.state().core.close() {
            self.stop.cancel(resident::Connected::disposal_reason());
            self.changed.send_replace(());
        }
    }

    pub(in crate::agent::team) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poison| poison.into_inner())
    }

    pub(in crate::agent::team) fn now(&self) -> Moment {
        self.clock.now()
    }

    pub(super) fn observe_invocation(&self, member: &str, signal: Cancel) {
        if let Some(control) = &self.control {
            control.observe(member, signal);
        }
    }

    pub(super) fn snapshot(&self) -> Result<TeamSnapshot, Error> {
        self.state().core.snapshot(self.now())
    }
    pub(super) fn messages(&self) -> Vec<AgentMessageRecord> {
        self.state().core.messages()
    }

    pub(super) fn open(
        self: &Arc<Self>,
        entries: Vec<Entry>,
        id: Option<String>,
        owner: std::sync::Weak<Driver>,
    ) -> Result<Vec<(String, u32)>, Error> {
        let mut state = self.state();
        let limits = state.core.wait_limits();
        let ports = state.core.connect(entries, self.now(), |entry| {
            let (mut builder, profile, saved) = entry.session;
            let agent = &mut builder.agent;
            let definition = Arc::make_mut(&mut agent.definition);
            let identity = definition.id.clone();
            for control in profile.install(definition, (&self.id, &entry.name), limits)? {
                let name = control.schema().name;
                let tool = LocalTool {
                    team: Arc::downgrade(self),
                    sender: super::dispatch::Sender::Slot(entry.slot),
                    control,
                };
                Arc::make_mut(&mut agent.tools).insert(name, Arc::new(tool));
            }
            let mut port = builder.open_with(saved)?;
            let conversation = profile.bind(
                &mut port.state,
                &mut port.resources.requests,
                (id.as_deref(), entry.role),
            )?;
            Ok((
                (entry.name, port, identity.clone(), conversation.clone()),
                profile,
                identity,
                conversation,
            ))
        })?;
        let mut names = Vec::new();
        for (slot, (name, port, id, conversation)) in ports {
            state.members.insert(
                slot,
                Arc::new(super::port::SdkSession {
                    owner: owner.clone(),
                    shared: Arc::downgrade(self),
                    slot,
                    definition: super::SessionDefinition::new(id),
                    conversation,
                }),
            );
            state.ports.insert(slot, Arc::new(AsyncMutex::new(port)));
            names.push((name, slot));
        }
        drop(state);
        self.publish();
        Ok(names)
    }

    pub(super) fn wake(self: &Arc<Self>, slot: u32) {
        let done = Cancel::new();
        self.state().tasks.insert(slot, done.clone());
        tokio::spawn(self.clone().serve(slot, done));
    }

    pub(super) async fn timer(&self, deadline: Option<std::time::Duration>) {
        match deadline {
            Some(limit) => tokio::time::sleep_until(self.epoch + limit).await,
            None => std::future::pending().await,
        }
    }

    pub(super) async fn turn(
        self: &Arc<Self>,
        slot: u32,
        input: Option<super::stream::Start>,
    ) -> Result<Response, Error> {
        let port = self
            .state()
            .ports
            .get(&slot)
            .cloned()
            .ok_or(Error::Team(super::super::TeamError::Closed))?;
        let (mut session, action) = {
            let guard = match port.try_lock() {
                Ok(session) => session,
                Err(_) => {
                    self.state().core.busy(slot, false)?;
                    port.lock().await
                }
            };
            let action = self
                .state()
                .core
                .start(slot, false)?
                .ok_or(Error::Team(super::super::TeamError::Detached))?;
            (guard, action)
        };
        self.publish();
        let mut guard = Active {
            team: self,
            slot,
            active: true,
        };
        let changed = self.changed.subscribe();
        let mut turn = super::stream::Invocation::new(self, slot, action);
        let reply = turn.run(&mut session, input, changed).await;
        guard.finish(&reply, Some(&session.state));
        turn.terminal().await;
        reply
    }
}

struct Active<'a> {
    team: &'a Arc<Shared>,
    slot: u32,
    active: bool,
}

impl Active<'_> {
    fn finish(&mut self, reply: &Result<Response, Error>, session: Option<&crate::core::run_engine::agent::Session>) {
        self.active = false;
        let _ = self
            .team
            .state()
            .core
            .settle(self.slot, reply, (session, self.team.now()));
        self.team.publish();
        self.team.changed.send_replace(());
    }
}

impl Drop for Active<'_> {
    fn drop(&mut self) {
        if self.active {
            self.finish(
                &Err(Error::Cancelled {
                    reason: "run dropped".into(),
                }),
                None,
            );
        }
    }
}
