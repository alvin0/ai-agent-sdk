//! Keep lifecycle startup, route changes and close/reset generations in the session.
use super::{Decision, Event, Resolution};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::run_engine) enum Source {
    #[default]
    Startup,
    Resume,
}

impl Source {
    pub(in crate::run_engine) const fn resumed() -> Self {
        Self::Resume
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::run_engine) enum End {
    Close,
    Reset,
    Error,
}

impl End {
    pub(in crate::run_engine) const fn name(self) -> &'static str {
        match self {
            Self::Close => "close",
            Self::Reset => "reset",
            Self::Error => "error",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(in crate::run_engine) struct Route {
    pub(in crate::run_engine) provider: String,
    pub(in crate::run_engine) model: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct Worker {
    pub(in crate::run_engine) agent_id: String,
    pub(in crate::run_engine) agent_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::run_engine) task: Option<String>,
}

impl Worker {
    pub(in crate::run_engine) fn attached(
        peer: bool,
        id: &str,
        kind: Option<&str>,
        task: Option<&str>,
    ) -> Option<Self> {
        peer.then(|| Self {
            agent_id: id.to_owned(),
            agent_type: kind.unwrap_or("worker").to_owned(),
            task: task.map(str::to_owned),
        })
    }
}

#[derive(Default)]
pub(in crate::run_engine) struct Session {
    source: Source,
    opened: bool,
    model: Option<Route>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub(in crate::run_engine) enum Intent {
    SubagentStart {
        worker: Worker,
    },
    SubagentStop {
        worker: Worker,
        last_assistant_message: String,
        stop_hook_active: bool,
    },
    End {
        reason: End,
    },
    Start {
        source: Source,
    },
    InstructionsLoaded {
        // The admission wire historically calls the system instruction source "id".
        #[serde(rename = "id")]
        source: String,
        load_reason: super::data::HookLoadReason,
    },
    PreModelSwitch {
        from: Route,
        to: Route,
    },
    PostModelSwitch {
        from: Route,
        to: Route,
    },
}

impl Intent {
    pub(in crate::run_engine) const fn event(&self) -> Event {
        match self {
            Self::SubagentStart { .. } => Event::SubagentStart,
            Self::SubagentStop { .. } => Event::SubagentStop,
            Self::Start { .. } => Event::SessionStart,
            Self::End { .. } => Event::SessionEnd,
            Self::InstructionsLoaded { .. } => Event::InstructionsLoaded,
            Self::PreModelSwitch { .. } => Event::PreModelSwitch,
            Self::PostModelSwitch { .. } => Event::PostModelSwitch,
        }
    }

    pub(in crate::run_engine) fn subject(&self) -> Option<&str> {
        match self {
            Self::SubagentStart { worker } | Self::SubagentStop { worker, .. } => Some(&worker.agent_type),
            Self::End { reason } => Some(reason.name()),
            Self::Start {
                source: Source::Startup,
            } => Some("startup"),
            Self::Start { source: Source::Resume } => Some("resume"),
            Self::InstructionsLoaded { load_reason, .. } => Some(load_reason.name()),
            Self::PreModelSwitch { to, .. } | Self::PostModelSwitch { to, .. } => Some(&to.model),
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(in crate::run_engine) enum Fault {
    Order,
    Stopped(String),
    RouteDenied(String),
}

pub(in crate::run_engine) struct Prepare {
    intents: VecDeque<Intent>,
    pending: Option<Intent>,
    blocked: Option<String>,
}

impl Session {
    pub(in crate::run_engine) fn new(source: Source) -> Self {
        Self {
            source,
            ..Self::default()
        }
    }

    pub(in crate::run_engine) fn end(&mut self, reason: End) -> Option<Intent> {
        if !matches!(reason, End::Error) {
            self.model = None;
        }
        self.source = Source::Startup;
        std::mem::take(&mut self.opened).then_some(Intent::End { reason })
    }

    pub(in crate::run_engine) fn prime_route(&mut self, initial: Route) {
        self.model.get_or_insert(initial);
    }

    pub(in crate::run_engine) fn prepare(
        &mut self,
        route: Route,
        (instructions, overlay): (Option<String>, bool),
    ) -> Prepare {
        let mut intents = VecDeque::new();
        if !self.opened {
            self.opened = true;
            intents.push_back(Intent::Start { source: self.source });
            if let Some(id) = instructions {
                intents.push_back(Intent::InstructionsLoaded {
                    source: id,
                    load_reason: super::data::HookLoadReason::SessionStart,
                });
            }
        }
        match &self.model {
            Some(previous) if previous != &route => intents.push_back(Intent::PreModelSwitch {
                from: previous.clone(),
                to: route,
            }),
            _ => self.model = Some(route),
        }
        if overlay {
            intents.push_back(Intent::InstructionsLoaded {
                source: "invocation-instructions".into(),
                load_reason: super::data::HookLoadReason::Lazy,
            });
        }
        Prepare {
            intents,
            pending: None,
            blocked: None,
        }
    }
}

impl Prepare {
    pub(in crate::run_engine) fn worker(&mut self, worker: Worker) {
        self.intents.push_back(Intent::SubagentStart { worker });
    }
    pub(in crate::run_engine) fn next(&mut self) -> Result<Option<&Intent>, Fault> {
        if self.pending.is_some() {
            return Err(Fault::Order);
        }
        self.pending = self.intents.pop_front();
        Ok(self.pending.as_ref())
    }

    pub(in crate::run_engine) fn settle(&mut self, session: &mut Session, result: &Resolution) -> Result<(), Fault> {
        let current = self.pending.take().ok_or(Fault::Order)?;
        if let Some(reason) = self.blocked.take() {
            return Err(Fault::Stopped(reason));
        }
        if let Intent::SubagentStart { worker } = &current {
            let denial = match &result.decision {
                Some((Decision::Block, message)) => {
                    Some(message.as_deref().unwrap_or("subagent start blocked by hook"))
                }
                _ => None,
            };
            if let Some(reason) = result.stop.as_deref().or(denial) {
                self.blocked = Some(reason.to_owned());
                self.intents.push_front(Intent::SubagentStop {
                    worker: worker.clone(),
                    last_assistant_message: String::new(),
                    stop_hook_active: false,
                });
                return Ok(());
            }
        }
        if let Some(reason) = &result.stop {
            return Err(Fault::Stopped(reason.clone()));
        }
        if let (Intent::PreModelSwitch { from, to }, Some((Decision::Deny, reason))) = (&current, &result.decision) {
            let reason = reason.clone().unwrap_or_else(|| {
                format!(
                    "Lifecycle hook denied model switch from '{}/{}' to '{}/{}'",
                    from.provider, from.model, to.provider, to.model,
                )
            });
            return Err(Fault::RouteDenied(reason));
        }
        match current {
            Intent::PreModelSwitch { from, to } => {
                session.model = Some(to.clone());
                self.intents.push_front(Intent::PostModelSwitch { from, to });
            }
            Intent::SubagentStart { .. }
            | Intent::SubagentStop { .. }
            | Intent::Start { .. }
            | Intent::InstructionsLoaded { .. }
            | Intent::PostModelSwitch { .. }
            | Intent::End { .. } => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Decision, Fault, Intent, Resolution, Route, Session, Source};

    fn route(provider: &str) -> Route {
        Route {
            provider: provider.into(),
            model: "same".into(),
        }
    }

    #[test]
    fn switching_provider_requires_a_receipt_before_the_route_changes() -> Result<(), Fault> {
        let mut lifecycle = Session::new(Source::resumed());
        let mut prepare = lifecycle.prepare(route("one"), (None, false));
        assert!(matches!(
            prepare.next()?,
            Some(Intent::Start { source: Source::Resume })
        ));
        prepare.settle(&mut lifecycle, &Resolution::default())?;
        assert!(prepare.next()?.is_none());
        let mut switching = lifecycle.prepare(route("two"), (None, false));
        assert!(matches!(switching.next()?, Some(Intent::PreModelSwitch { .. })));
        let denied = Resolution {
            decision: Some((Decision::Deny, None)),
            ..Resolution::default()
        };
        assert!(matches!(
            switching.settle(&mut lifecycle, &denied),
            Err(Fault::RouteDenied(_))
        ));
        assert_eq!(lifecycle.model, Some(route("one")));
        Ok(())
    }
}
