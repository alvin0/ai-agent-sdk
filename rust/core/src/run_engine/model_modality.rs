//! Strict input coverage checks precede provider and tool effects.
use super::Messages;
use super::{AgentRun, Effect, Fault, Phase, Step, report::Status};
use serde::{Deserialize, Serialize};

/// Input or output vocabulary declared by a model. Missing capabilities permit all inputs.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "lowercase", from = "String")]
pub enum Kind {
    /// Text content.
    Text,
    /// An image or a provider image reference.
    Image,
    /// A document or a provider document reference.
    Document,
    /// A modality that does not affect image or document support.
    Other,
    /// A provider extension, retained verbatim. Construct with [Kind::from].
    #[serde(untagged)]
    Extended(Extension),
}

/// An extension that is distinct from every built-in modality.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Extension(std::sync::Arc<str>);

impl From<&str> for Kind {
    fn from(name: &str) -> Self {
        match name {
            "text" => Self::Text,
            "image" => Self::Image,
            "document" => Self::Document,
            "other" => Self::Other,
            _ => Self::Extended(Extension(name.into())),
        }
    }
}

impl From<String> for Kind {
    fn from(name: String) -> Self {
        Self::from(name.as_str())
    }
}

impl AsRef<str> for Kind {
    fn as_ref(&self) -> &str {
        match self {
            Self::Text => "text",
            Self::Image => "image",
            Self::Document => "document",
            Self::Other => "other",
            Self::Extended(value) => &value.0,
        }
    }
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StrictInput {
    #[serde(default)]
    image: bool,
    #[serde(default)]
    document: bool,
    #[serde(skip)]
    typed: bool,
}

impl StrictInput {
    pub(super) fn typed(image: bool, document: bool) -> Self {
        Self {
            image,
            document,
            typed: true,
        }
    }
    fn required(&self, history: &Messages) -> Option<Self> {
        if !self.image && !self.document {
            return None;
        }
        let kinds = history.attachments();
        let image = self.image && kinds.image;
        let document = self.document && kinds.document;
        (image || document).then_some(Self {
            image,
            document,
            ..*self
        })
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
            use crate::model_limits::ModelInputPlan;
            let refusal = match kind {
                Kind::Image => ModelInputPlan::RequireImage,
                Kind::Document => ModelInputPlan::RequireDocument,
                _ => return Err(Fault::CompletionKind),
            };
            let (code, message) = refusal.failure(&model);
            if required.typed {
                let failure = super::ModelFailure::local(code, message);
                self.finish(step, super::Reason::Error { failure });
            } else {
                step.effects.push(Effect::RejectModelInput {
                    id: self.next_id()?,
                    code,
                    message,
                });
            }
            return Ok(());
        }
        self.begin_turn(step)
    }
}
