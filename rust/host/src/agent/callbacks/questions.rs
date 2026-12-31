//! In-flight prompts remain owned by the run across polls of the event reader.
use super::{Handlers, Requests, SessionBuilder, Task};
use crate::core::run_engine::{Completion, EffectId, SlotId};
use crate::{AgentBuilder, AgentMode, Commentary, Error, UserInputDecision, UserInputRequest, UserInputRequestId};
use std::{future::Future, sync::Arc, time::Duration};
use tokio::time::{Instant, timeout_at};

pub(in crate::agent) type Ask =
    Box<dyn Fn(Arc<UserInputRequest>) -> Result<Task<UserInputDecision>, Error> + Send + Sync>;
impl AgentBuilder {
    /// Select the turn policy. Defaults to basic. Deep human-in-the-loop requires a question handler.
    pub fn mode(mut self, mode: AgentMode) -> Self {
        self.definition.mode = mode;
        self
    }

    /// Set the intermediate commentary policy. Automatic by default.
    pub fn commentary(mut self, policy: Commentary) -> Self {
        self.definition.commentary = policy;
        self
    }
}

impl SessionBuilder {
    /// Handle a question in a deep run. Without a handler the ordinary deep mode omits the question tool.
    pub fn user_input<F, Fut>(mut self, handler: F) -> Self
    where
        F: Fn(Arc<UserInputRequest>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = UserInputDecision> + Send + 'static,
    {
        self.handlers.ask = Some(Box::new(move |input| Ok(Box::pin(handler(input)))));
        self
    }

    /// Use a fixed reply for every question. By default no user-input broker is installed.
    pub fn fixed_user_input_broker(self, response: impl Into<UserInputDecision>) -> Self {
        let decision = response.into();
        self.user_input(move |_| std::future::ready(decision.clone()))
    }

    /// Time available for a reply. Defaults to the enclosing run deadline.
    pub fn user_input_timeout(mut self, timeout: Duration) -> Self {
        self.handlers.input_timeout = Some(timeout);
        self
    }
}

pub(super) struct Prompt {
    key: UserInputRequestId,
    answer: Task<UserInputDecision>,
    deadline: Option<Instant>,
}

impl Requests {
    pub(super) fn ask(
        &mut self,
        handlers: &Handlers,
        ids: (EffectId, SlotId),
        question: (Arc<UserInputRequest>, Option<u32>),
    ) -> Result<Task<Completion>, Error> {
        let (id, slot) = ids;
        let (request, timeout) = question;
        let deadline = timeout.map(|ms| Instant::now() + Duration::from_millis(u64::from(ms)));
        let key = request.request_id.clone();
        let ask = handlers
            .ask
            .as_ref()
            .ok_or_else(|| Error::host("missing question handler"))?;
        let answer = ask(request)?;
        self.questions.insert(slot, Prompt { key, deadline, answer });
        Ok(Box::pin(async move { Completion::UserInputOpened { id } }))
    }

    pub(super) fn answer(&mut self, id: EffectId, slot: SlotId) -> Result<Task<Completion>, Error> {
        let prompt = self
            .questions
            .remove(&slot)
            .ok_or_else(|| Error::host("unknown question"))?;
        Ok(Box::pin(async move {
            let reply = match prompt.deadline {
                None => Some(prompt.answer.await),
                Some(time) => timeout_at(time, prompt.answer).await.ok(),
            };
            Completion::user_input(id, prompt.key, reply)
        }))
    }
}
