//! Project only the request copy of the messages. The session retains the originals.
use super::{Error, Model, ModelRequest, RequestTemplate};
use crate::{
    leaf::message,
    model::{ContentBlock, ExtraFields},
    model_limits::{ModelInputFact, model_input_plan},
    run_engine::{Completion, EffectId, model_modality::StrictInput},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

/// An input block the selected model can read. No declared list means unrestricted input.
pub type InputModality = crate::run_engine::model_modality::Kind;

/// What to do when a selected model lacks support for an input block.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InputPolicy {
    /// Replace unsupported blocks with text for the model only. This is the default.
    #[default]
    Project,
    /// Decline the turn before starting a request.
    Strict,
}

impl InputPolicy {
    fn fact(self) -> u32 {
        match self {
            Self::Project => crate::model_limits::PROJECT,
            Self::Strict => crate::model_limits::STRICT,
        }
    }
}

impl RequestTemplate {
    /// Set the image policy for this invocation. Defaults to projection.
    pub fn with_image_policy(&self, image_policy: InputPolicy) -> Self {
        let mut request = self.clone();
        request.image_policy = image_policy;
        request
    }

    /// Set the document policy for this invocation. Defaults to projection.
    pub fn with_document_policy(&self, document_policy: InputPolicy) -> Self {
        let mut request = self.clone();
        request.document_policy = document_policy;
        request
    }

    pub(super) fn strict(&self) -> StrictInput {
        StrictInput::typed(
            self.image_policy == InputPolicy::Strict,
            self.document_policy == InputPolicy::Strict,
        )
    }

    /// Supply the selected provider's advertised modalities for the engine's preflight check.
    pub fn resolve_input(&self, id: EffectId, provider: &dyn Model) -> Completion {
        let model = self.model().to_owned();
        let modalities = provider.input_modalities(&model).map(<[_]>::to_vec);
        Completion::ModelInputResolved { id, model, modalities }
    }

    /// Apply provider capabilities to this request. Unknown modalities leave the input unchanged.
    pub fn project(&self, request: &mut ModelRequest, provider: &dyn Model) -> Result<(), Error> {
        let media = request.messages.attachments();
        if !media.image && !media.document {
            return Ok(());
        }
        let Some(supported) = provider.input_modalities(&request.model) else {
            return Ok(());
        };
        let plan = model_input_plan(|fact| {
            Ok::<_, Error>(match fact {
                ModelInputFact::UnsupportedImage => {
                    u32::from(media.image && !supported.contains(&InputModality::Image))
                }
                ModelInputFact::UnsupportedDocument => {
                    u32::from(media.document && !supported.contains(&InputModality::Document))
                }
                ModelInputFact::ImagePolicy => self.image_policy.fact(),
                ModelInputFact::DocumentPolicy => self.document_policy.fact(),
            })
        })?;
        let Some((image, document)) = plan.projection() else {
            let failure = plan.failure(&request.model);
            return Err(Error::model(failure.0, failure.1));
        };
        if image || document {
            replace(request, image, document)?;
        }
        Ok(())
    }
}

fn replace(request: &mut ModelRequest, image: bool, document: bool) -> Result<(), Error> {
    let affected = |block: &ContentBlock| image && block.kind == "image" || document && block.kind == "document";
    for row in request.messages.iter_mut() {
        if !row.content.iter().any(affected) {
            continue;
        }
        for block in &mut Arc::make_mut(row).content {
            if affected(block) {
                *block = placeholder(block)?;
            }
        }
    }
    Ok(())
}

fn placeholder(block: &ContentBlock) -> Result<ContentBlock, Error> {
    let source = block.fields.get("source");
    let kind = source.and_then(|item| item.get("kind")?.as_str());
    let key = message::source_detail(|name| Ok::<_, Error>(kind == Some(name)))?;
    let detail = block
        .fields
        .get("filename")
        .or_else(|| source?.get(key))
        .and_then(Value::as_str);
    let text = message::omitted(&block.kind, detail);
    Ok(ContentBlock {
        kind: "text".into(),
        fields: ExtraFields::from_iter([("text".into(), text.into())]),
    })
}
