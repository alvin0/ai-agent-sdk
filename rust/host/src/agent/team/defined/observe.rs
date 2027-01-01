//! Observer handles are cloned before delivery. Callbacks run without holding the team or session registry lock.
use super::super::{AgentTeamEvent, AgentTeamOptions, progress::RunFn};
use super::{AgentTeam, Driver, Error, Shared};
use std::sync::{Arc, Weak};

type Listener = Arc<dyn Fn(&AgentTeamEvent) -> Result<(), Error> + Send + Sync>;

/// Pending team with no sessions. By default events are not collected.
pub struct AgentTeamBuilder {
    id: String,
    pub(super) config: Configuration,
}

#[derive(Default)]
pub(super) struct Configuration {
    pub(super) control: Option<super::port::Controller>,
    pub(super) options: AgentTeamOptions,
    pub(super) event: Option<Listener>,
    pub(super) agent: Option<RunFn>,
}

impl AgentTeamBuilder {
    /// Set the admission, ancestry and timeout policy. Uses [AgentTeamOptions] defaults when omitted.
    pub fn options(mut self, options: AgentTeamOptions) -> Self {
        self.config.options = options;
        self
    }

    /// Observe team events synchronously. An observer failure does not fail the reported operation.
    pub fn on_event(mut self, handler: impl Fn(&AgentTeamEvent) -> Result<(), Error> + Send + Sync + 'static) -> Self {
        self.config.event = Some(Arc::new(handler));
        self
    }

    /// Observe events of team-owned wakes in order. Direct runs use their caller's stream.
    pub fn on_agent_event<F, Fut>(mut self, handler: F) -> Self
    where
        F: Fn(String, crate::Event) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.config.agent = Some(Arc::new(move |name, event| Box::pin(handler(name, event))));
        self
    }

    /// Validate the options and create an empty, independently owned team.
    pub fn open(self) -> Result<AgentTeam, Error> {
        Ok(AgentTeam(Arc::new(Driver::new(self.id, self.config)?)))
    }
}

impl AgentTeam {
    /// Configure an empty team. No listeners are installed by default.
    pub fn builder(id: impl Into<String>) -> AgentTeamBuilder {
        AgentTeamBuilder {
            id: id.into(),
            config: Configuration::default(),
        }
    }

    /// Subscribe from this point until the returned handle is dropped.
    pub fn subscribe(
        &self,
        handler: impl Fn(&AgentTeamEvent) -> Result<(), Error> + Send + Sync + 'static,
    ) -> Result<AgentTeamSubscription, Error> {
        let shared = &self.0.shared;
        let mut state = shared.state();
        let handler: Listener = Arc::new(handler);
        state.hooks.listeners.push(handler.clone());
        state.core.listen(true);
        Ok(AgentTeamSubscription {
            team: Arc::downgrade(shared),
            handler,
        })
    }
}

/// Dropping this handle removes exactly this listener. It does not keep the team alive.
pub struct AgentTeamSubscription {
    team: Weak<Shared>,
    handler: Listener,
}

impl Drop for AgentTeamSubscription {
    fn drop(&mut self) {
        if let Some(team) = self.team.upgrade() {
            let mut state = team.state();
            state.hooks.listeners.retain(|f| !Arc::ptr_eq(f, &self.handler));
            if state.hooks.listeners.is_empty() {
                state.core.listen(false);
            }
        }
    }
}

pub(super) struct Hooks {
    listeners: Vec<Listener>,
    delivering: bool,
}

impl Hooks {
    pub(super) fn new(main: Option<Listener>) -> Self {
        Self {
            listeners: main.into_iter().collect(),
            delivering: false,
        }
    }
}

fn notify(callbacks: &[Listener], event: &AgentTeamEvent) {
    for callback in callbacks {
        let _ = callback(event);
    }
}

impl Shared {
    pub(in crate::agent::team) fn publish(&self) {
        let mut state = self.state();
        if state.hooks.delivering {
            return;
        }
        state.hooks.delivering = true;
        while !state.hooks.listeners.is_empty() {
            let events = state.core.take_events();
            if events.is_empty() {
                break;
            }
            let callbacks = state.hooks.listeners.clone();
            drop(state);
            for event in events {
                notify(&callbacks, &event);
            }
            state = self.state();
        }
        state.hooks.delivering = false;
        if state.core.advance_disposal() {
            let listeners = std::mem::take(&mut state.hooks.listeners);
            drop(state);
            drop(listeners);
        }
    }
}
