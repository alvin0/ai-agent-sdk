use super::{AgentRun, Fault, FinishMode, Projection, Step, emit_ends};
impl AgentRun {
    pub(super) fn project_answer(
        &mut self,
        step: &mut Step,
        (text, clear): (Option<Projection>, bool),
        (indexes, message, mode): (&[u64], Option<&std::sync::Arc<crate::model::Message>>, FinishMode),
    ) -> Result<(), Fault> {
        match text {
            Some(Projection::Block(index)) => {
                self.text = crate::run_engine::text::Text::block(message.ok_or(Fault::InvalidModelOutput)?, index)
            }
            Some(Projection::Joined(text)) => self.text = text.into(),
            None if clear => self.text = Default::default(),
            None => {}
        }
        if self.config.emit_events
            && let Some(message) = message
        {
            emit_ends(
                step,
                (indexes, &message.content),
                !matches!(mode, FinishMode::Complete),
                Some(message),
            );
        }
        Ok(())
    }
}
