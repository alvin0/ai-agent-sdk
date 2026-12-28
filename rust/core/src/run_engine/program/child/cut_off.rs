//! A program that ends cuts off its open child. The callbacks behind a body that had started still
//! hear of the call, but nobody reads their answers.
use super::{Child, Completion, Effect, HostValueId, Phase, Review, Step, Ticket, ToolSettlementOutcome};
use crate::run_engine::{Fault, thrown::cancelled};

impl Child {
    /// Returns the step that the host still has to take. A body that ended before its program keeps
    /// its own result.
    pub(in crate::run_engine::program) fn cut_off(
        &mut self,
        reply: Option<Completion>,
    ) -> Result<Option<Step<'_>>, Fault> {
        let (args, outcome) = match (std::mem::replace(&mut self.phase, Phase::Done), reply) {
            (Phase::Executing(Some(args)), Some(Completion::Executed { outcome })) => (args, outcome.accept(true)?),
            (Phase::Executing(Some(args)), _) => (args, cancelled().into()),
            (Phase::Asking(question), _) => (question.args(), cancelled().into()),
            (Phase::Reviewing(_, wave), Some(Completion::Reviewed { review, .. })) => {
                if let (Some(registry), Some(wave)) = (&self.config.lifecycle, wave)
                    && !matches!(review, Review::Throw(_))
                {
                    registry.cut_off_child(&wave)?;
                }
                return Ok(None);
            }
            (phase, _) => {
                self.phase = phase;
                return Ok(None);
            }
        };
        self.ticket = Ticket(self.ticket.0.checked_add(1).ok_or(Fault::IdExhausted)?);
        self.tell_callbacks(args, outcome)
    }

    fn tell_callbacks(&mut self, args: HostValueId, outcome: ToolSettlementOutcome) -> Result<Option<Step<'_>>, Fault> {
        let step = self.settled(Some(args), outcome)?;
        if step.effect.is_none() {
            return Ok(None);
        }
        let Phase::Reviewing(result, wave) = &self.phase else {
            return Ok(None);
        };
        if self.after.is_empty() {
            if let (Some(registry), Some(wave)) = (&self.config.lifecycle, wave) {
                registry.cut_off_child(wave)?;
            }
            return Ok(None);
        }
        // The hooks behind the callbacks do not run after the end of the program.
        Ok(Some(self.effect(Effect::Review {
            hook: None,
            args,
            callbacks: &self.after,
            result,
        })))
    }
}
