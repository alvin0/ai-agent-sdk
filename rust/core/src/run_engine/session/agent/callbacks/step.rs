use super::{Arc, Completion, EffectId, Error, Message, StepAction};
impl StepAction {
    /// Continue a successful application hook using the edited messages when supplied.
    pub async fn projected<F, Fut>(self, id: EffectId, original: Vec<Arc<Message>>, optimize: F) -> Completion
    where
        F: FnOnce(Vec<Arc<Message>>) -> Fut,
        Fut: Future<Output = Result<Vec<Arc<Message>>, Error>>,
    {
        let result = crate::memory::optimizer_policy::after_application(
            Ok(self),
            |answer| Ok(matches!(answer, Self::Reject(_))),
            move |answer| async move {
                let messages = match answer {
                    Self::Replace(list) => list,
                    Self::Prepend(mut list) => {
                        list.extend(original);
                        list
                    }
                    _ => original,
                };
                optimize(messages).await.map(Self::Replace)
            },
        )
        .await;
        Completion::step_answer(id, result.unwrap_or_else(|error| Self::Reject(error.to_string())))
    }
}

impl Completion {
    /// Acknowledge only persisted requests. A failed checkpoint is reported before dispatch.
    pub async fn model_checkpoint(id: EffectId, result: Result<(), Error>, expose: impl FnOnce()) -> Self {
        let answer = crate::memory::optimizer_policy::after_application(
            result,
            |_| Ok(false),
            |()| async move {
                expose();
                Ok(())
            },
        )
        .await;
        let diagnostic = answer.err().map(Error::hook_diagnostic);
        Self::CheckpointModel {
            id,
            failure: diagnostic.as_ref().map(|e| e.message().into()),
            diagnostic,
        }
    }
}
