//! Inject and inspect without borrowing a running session. There is no background reader.
use super::{AgentTeamSession, Error, TeamPort};
use crate::{
    Cancel, Session, UserMessage,
    core::run_engine::agent::{self, sources::TeamCatalog},
};
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

pub(in crate::agent::team::defined) struct Controller {
    team: Arc<dyn TeamPort>,
    name: String,
    original: Mutex<Option<Arc<TeamCatalog>>>,
    waiting: Mutex<Vec<Inquiry>>,
}

pub(super) struct Receipt {
    pub(super) count: u32,
    pub(super) unanswered: bool,
}

struct Inquiry {
    message: Option<UserMessage>,
    sender: oneshot::Sender<Result<Receipt, Error>>,
}

impl Inquiry {
    fn answer(self, state: &mut agent::Session, host: &crate::agent::Resources) {
        let result = match self.message {
            Some(message) => host.identity::<16>().and_then(|id| state.inject(message, &id)),
            None => Ok(0),
        };
        let _ = self.sender.send(result.map(|count| Receipt {
            count,
            unanswered: state.has_unanswered_input(),
        }));
    }
}

impl Controller {
    pub(super) fn new(team: Arc<dyn TeamPort>, name: &str) -> Self {
        Self {
            team,
            name: name.to_owned(),
            original: Mutex::default(),
            waiting: Mutex::default(),
        }
    }

    pub(in crate::agent::team::defined) fn observe(&self, sender: &str, signal: Cancel) {
        let _ = self.team.observe_invocation(sender, signal);
    }

    pub(in crate::agent::team::defined) fn prepare(&self, session: &mut Session) -> Result<(), Error> {
        let host = &mut session.resources;
        let full = self
            .original
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get_or_insert_with(|| Arc::new(TeamCatalog::new(&host.requests, &host.tools)))
            .clone();
        let instructions = self.team.instructions_for(&self.name)?;
        let mut tools = full.tools();
        if full.needs_filter() {
            self.team.filter_catalog(&self.name, &mut tools)?;
        }
        full.bind(
            &mut session.state,
            (&mut host.requests, &mut host.tools),
            (instructions, tools),
        )
    }

    pub(in crate::agent) fn drain(&self, state: &mut agent::Session, host: &crate::agent::Resources) {
        let requests = std::mem::take(&mut *self.waiting.lock().unwrap_or_else(|p| p.into_inner()));
        for request in requests {
            request.answer(state, host);
        }
    }
}

impl AgentTeamSession {
    pub(super) async fn query(&self, message: Option<UserMessage>) -> Result<Receipt, Error> {
        let shared = &self.team.0.shared;
        let port = shared
            .state()
            .ports
            .get(&self.slot)
            .cloned()
            .ok_or(Error::Team(super::super::super::TeamError::Detached))?;
        let control = shared
            .control
            .as_ref()
            .ok_or_else(|| Error::host("missing team port"))?;
        let (sender, mut response) = oneshot::channel();
        control
            .waiting
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(Inquiry { message, sender });
        shared.changed.send_replace(());
        let received = tokio::select! {
            biased;
            response=&mut response=>response,
            mut guard=port.lock()=>{
                let session=&mut *guard;
                control.drain(&mut session.state,&session.resources);
                drop(guard);
                response.await
            }
        };
        received.map_err(|_| Error::Team(super::super::super::TeamError::Detached))?
    }
}
