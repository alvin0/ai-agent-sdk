//! Drive one session per authenticated conversation.
use super::{A2aError, AgentCard, SendMessage, ServerCallContext, Task, TaskStore};
use crate::core::a2a::peer::{CONTEXT_TTL, CONTEXTS};
use crate::{Agent, Runtime, Session};
use std::collections::HashMap;
use tokio::time::{Duration, Instant};

/// A serial A2A executor over a runtime, definition and application task store.
/// Sessions expire after 30 idle minutes and do not survive executor replacement.
pub struct AgentServer<S> {
    card: AgentCard,
    runtime: Runtime,
    agent: Agent,
    store: S,
    sessions: HashMap<(ServerCallContext, String), (Instant, Session)>,
}

impl<S: TaskStore> AgentServer<S> {
    /// Start with an empty conversation cache. The caller owns runtime shutdown.
    pub fn new(card: AgentCard, runtime: Runtime, agent: Agent, store: S) -> Self {
        Self {
            card,
            runtime,
            agent,
            store,
            sessions: HashMap::new(),
        }
    }

    /// The publicly advertised identity.
    pub fn agent_card(&self) -> &AgentCard {
        &self.card
    }

    /// Submit work, persist transitions and wait for a terminal state.
    /// Failed runs produce a failed task without publishing private execution details.
    pub async fn send_message(&mut self, caller: &ServerCallContext, input: SendMessage) -> Result<Task, A2aError> {
        caller.validate()?;
        let context = match input.context_id {
            Some(value) => value,
            None => identifier()?,
        };
        let task = Task::submitted(identifier()?, context)?;
        let key = (caller.clone(), task.context_id.clone());
        let session = Self::acquire(&mut self.sessions, (&self.runtime, &self.agent), key)?;
        let run = async move {
            let (time, session) = session;
            let result = session.run(input.text).await;
            *time = Instant::now();
            result
                .map(|response| response.text)
                .map_err(|e| A2aError(e.to_string()))
        };
        task.drive(&self.store, caller, (&self.card.name, run)).await
    }

    fn acquire<'a>(
        sessions: &'a mut HashMap<(ServerCallContext, String), (Instant, Session)>,
        (runtime, agent): (&Runtime, &Agent),
        key: (ServerCallContext, String),
    ) -> Result<&'a mut (Instant, Session), A2aError> {
        let ttl = Duration::from_millis(u64::from(CONTEXT_TTL));
        sessions.retain(|_, (last, _)| last.elapsed() < ttl);
        if !sessions.contains_key(&key) {
            if sessions.len() >= usize::try_from(CONTEXTS).unwrap_or(usize::MAX) {
                return Err(A2aError("A2A session capacity exceeded".into()));
            }
            let session = runtime.session(agent).open().map_err(|e| A2aError(e.to_string()))?;
            sessions.insert(key.clone(), (Instant::now(), session));
        }
        sessions
            .get_mut(&key)
            .ok_or_else(|| A2aError("Missing A2A session".into()))
    }
}

fn identifier() -> Result<String, A2aError> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| A2aError("Could not allocate A2A identifier".into()))?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}
