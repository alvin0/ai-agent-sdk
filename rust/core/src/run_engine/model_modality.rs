//! Strict input coverage checks precede provider and tool effects.
use super::{AgentRun, Effect, Fault, Phase, Step, report::Status};
use crate::model::Message;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Image,
    Document,
    #[serde(other)]
    Other,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StrictInput {
    #[serde(default)]
    image: bool,
    #[serde(default)]
    document: bool,
}

impl StrictInput {
    fn required(&self, history: &[std::sync::Arc<Message>]) -> Option<Self> {
        if !self.image && !self.document {
            return None;
        }
        let kinds = history
            .iter()
            .flat_map(|message| message.content.iter().map(|block| block.kind.as_str()));
        let image = self.image && kinds.clone().any(|kind| kind == "image");
        let document = self.document && kinds.clone().any(|kind| kind == "document");
        (image || document).then_some(Self { image, document })
    }

    fn unsupported(&self, catalog: &[Kind]) -> Option<Kind> {
        if self.image && !catalog.contains(&Kind::Image) {
            return Some(Kind::Image);
        }
        if self.document && !catalog.contains(&Kind::Document) {
            return Some(Kind::Document);
        }
        None
    }
}

impl AgentRun {
    pub(super) fn open_turn(&mut self, step: &mut Step) -> Result<(), Fault> {
        let Some(required) = self.strict_input.required(&self.history) else {
            return self.begin_turn(step);
        };
        // The turn does not begin with an input that the model cannot read.
        self.opened.skills = Some(Status::Success);
        self.phase = Phase::ModelInput(required);
        step.effects.push(Effect::ResolveModelInput { id: self.next_id()? });
        Ok(())
    }

    pub(super) fn model_input_resolved(
        &mut self,
        step: &mut Step,
        model: String,
        input: Option<Vec<Kind>>,
    ) -> Result<(), Fault> {
        let current = std::mem::replace(&mut self.phase, Phase::Ready);
        let Phase::ModelInput(required) = current else {
            return Err(Fault::CompletionKind);
        };
        if let Some(kind) = input.as_deref().and_then(|kinds| required.unsupported(kinds)) {
            let (name, code) = match kind {
                Kind::Image => ("image", "UNSUPPORTED_IMAGE_INPUT"),
                Kind::Document => ("document", "UNSUPPORTED_DOCUMENT_INPUT"),
                Kind::Other => return Err(Fault::CompletionKind),
            };
            step.effects.push(Effect::RejectModelInput {
                id: self.next_id()?,
                code,
                message: format!("model {model} does not support required {name} input"),
            });
            return Ok(());
        }
        self.begin_turn(step)
    }
}
