//! Session ownership and wake scheduling. A running task holds shared state but never a strong team handle.
use super::{
    AgentMessageRecord, Clock, Error, LocalTool, Response, Session, SessionBuilder, TeamSnapshot, UserInput, resident,
};
use crate::{Cancel, Moment, agent::clock::System};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
};
use tokio::{
    sync::{Mutex as AsyncMutex, watch},
    time::Instant,
};

type Port = Arc<AsyncMutex<Session>>;
type Entry = resident::DefinedMember<(SessionBuilder, resident::Profile)>;

pub(super) struct Driver {
    closed: tokio::sync::OnceCell<Result<(), Error>>,
    pub(super) shared: Arc<Shared>,
}

pub(super) struct Shared {
    id: String,
    pub(super) epoch: Instant,
    clock: System,
    state: Mutex<State>,
    stop: Cancel,
    pub(super) changed: watch::Sender<()>,
}

pub(super) struct State {
    pub(super) core: resident::Connected,
    ports: BTreeMap<u32, Port>,
}

impl Driver {
    pub(super) fn new(id: String) -> Result<Self, Error> {
        let epoch = Instant::now();
        let clock = System::default();
        let core = resident::Connected::new(id.clone(), clock.now())?;
        Ok(Self {
            closed: Default::default(),
            shared: Arc::new(Shared {
                id,
                epoch,
                clock,
                state: Mutex::new(State {
                    core,
                    ports: BTreeMap::new(),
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
        let (deadline, ports) = {
            let state = self.shared.state();
            (
                state.core.disposal_deadline(),
                state.ports.values().cloned().collect::<Vec<_>>(),
            )
        };
        let wait = async {
            for port in ports {
                drop(port.lock().await);
            }
        };
        let timeout = tokio::time::sleep(deadline.duration());
        let settled = deadline.wait(wait, timeout).await;
        self.shared.state().ports.clear();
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
            self.stop.cancel(super::super::TeamError::Closed.to_string());
            self.changed.send_replace(());
        }
    }

    pub(super) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poison| poison.into_inner())
    }

    pub(super) fn now(&self) -> Moment {
        self.clock.now()
    }

    pub(super) fn snapshot(&self) -> Result<TeamSnapshot, Error> {
        Ok(self.state().core.snapshot(self.now()))
    }
    pub(super) fn messages(&self) -> Vec<AgentMessageRecord> {
        self.state().core.messages()
    }

    pub(super) fn open(self: &Arc<Self>, entries: Vec<Entry>, id: Option<String>) -> Result<Vec<(String, u32)>, Error> {
        let mut state = self.state();
        let ports = state.core.connect(entries, self.now(), |entry| {
            let (mut builder, profile) = entry.session;
            let agent = &mut builder.agent;
            let definition = Arc::make_mut(&mut agent.definition);
            let identity = definition.id.clone();
            for control in profile.install(definition, &self.id, &entry.name)? {
                let name = control.schema().name;
                let tool = LocalTool {
                    team: Arc::downgrade(self),
                    sender: entry.slot,
                    control,
                };
                Arc::make_mut(&mut agent.tools).insert(name, Arc::new(tool));
            }
            let mut port = builder.open()?;
            let conversation = profile.bind(&mut port.state, &mut port.resources.requests, id.as_deref())?;
            Ok(((entry.name, port), profile, identity, conversation))
        })?;
        let mut names = Vec::new();
        for (slot, (name, port)) in ports {
            state.ports.insert(slot, Arc::new(AsyncMutex::new(port)));
            names.push((name, slot));
        }
        Ok(names)
    }

    pub(super) fn wake(self: &Arc<Self>, slot: u32) {
        let team = self.clone();
        tokio::spawn(async move {
            let _ = team.turn(slot, None).await;
        });
    }

    pub(super) async fn turn(self: &Arc<Self>, slot: u32, input: Option<UserInput>) -> Result<Response, Error> {
        let port = self
            .state()
            .ports
            .get(&slot)
            .cloned()
            .ok_or(Error::Team(super::super::TeamError::Closed))?;
        let mut session = match port.try_lock() {
            Ok(session) => session,
            Err(_) => {
                self.state().core.busy(slot, input.is_none())?;
                port.lock().await
            }
        };
        if !self.state().core.start(slot, input.is_none())? {
            return Err(Error::Team(super::super::TeamError::Detached));
        }
        let mut guard = Active {
            team: self,
            slot,
            active: true,
        };
        let changed = self.changed.subscribe();
        let ready = self.state().core.deliver(slot, &mut session.state);
        let reply = match ready {
            Err(error) => Err(error),
            Ok(()) => {
                session
                    .connected(
                        (input.unwrap_or(UserInput::Pending), self.stop.clone()),
                        changed,
                        |session| self.state().core.deliver(slot, session),
                    )
                    .await
            }
        };
        guard.finish(&reply, Some(&session.state));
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
        let wake = self.team.state().core.settle(self.slot, reply, session);
        self.team.changed.send_replace(());
        if let Ok(true) = wake {
            self.team.wake(self.slot);
        }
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
