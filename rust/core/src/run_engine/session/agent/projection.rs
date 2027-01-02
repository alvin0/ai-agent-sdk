//! Project only the request copy of the messages. The session retains the originals.
use super::{Document, DocumentSource, Error, Image, ImageSource, Model, ModelRequest, RequestTemplate};
use crate::{
    leaf::message::media::{Media, Selection},
    model::{ContentBlock, Message},
    model_limits::{ModelInputFact, model_input_plan},
    run_engine::{Completion, EffectId, model_modality::StrictInput},
};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, sync::Arc};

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
        request.project_input(provider, self.image_policy, self.document_policy)
    }
}

impl ModelRequest {
    /// Project unsupported input on this request only. Unknown model capabilities leave it unchanged.
    /// Each medium defaults to [InputPolicy::Project] in agent sessions.
    pub fn project_input(
        &mut self,
        provider: &dyn Model,
        image: InputPolicy,
        document: InputPolicy,
    ) -> Result<(), Error> {
        let media = self.messages.attachments();
        if !media.image && !media.document {
            return Ok(());
        }
        let list = self.input_modalities.clone();
        let supported = crate::agent_definition::inherit::field(list.as_deref().map(Some), || {
            provider.input_modalities(&self.model)
        });
        let Some(supported) = supported else {
            return Ok(());
        };
        self.project_for_modalities(supported, image, document)
    }

    /// Use the call's explicit list of supported modalities instead of a model lookup.
    /// Strict policies reject before modifying the message list.
    pub fn project_for_modalities(
        &mut self,
        supported: &[InputModality],
        image: InputPolicy,
        document: InputPolicy,
    ) -> Result<(), Error> {
        let media = self.messages.attachments();
        let plan = model_input_plan(|fact| {
            Ok::<_, Error>(match fact {
                ModelInputFact::UnsupportedImage => {
                    u32::from(media.image && !supported.contains(&InputModality::Image))
                }
                ModelInputFact::UnsupportedDocument => {
                    u32::from(media.document && !supported.contains(&InputModality::Document))
                }
                ModelInputFact::ImagePolicy => image.fact(),
                ModelInputFact::DocumentPolicy => document.fact(),
            })
        })?;
        let Some((image, document)) = plan.projection() else {
            let failure = plan.failure(&self.model);
            return Err(Error::model(failure.0, failure.1));
        };
        if !image && !document {
            return Ok(());
        }
        let selected = Selection::new(image, document);
        for row in self.messages.iter_mut() {
            if selected.contains(&row.content) {
                selected.project(&mut Arc::make_mut(row).content);
            }
        }
        Ok(())
    }
}

/// Check for an image, including results nested in provider and application tools.
pub fn content_has_image(content: &[ContentBlock]) -> bool {
    Selection::from(Media::Image).contains(content)
}

/// Check for a document, including results nested in provider and application tools.
pub fn content_has_document(content: &[ContentBlock]) -> bool {
    Selection::from(Media::Document).contains(content)
}

/// Replace images with text. Borrow the history when no block changes.
pub fn project_images_for_text_model(messages: &[Message]) -> Cow<'_, [Message]> {
    Selection::from(Media::Image).projected(messages)
}

/// Replace documents with text. Borrow the history when no block changes.
pub fn project_documents_for_text_model(messages: &[Message]) -> Cow<'_, [Message]> {
    Selection::from(Media::Document).projected(messages)
}

/// Placeholder for an unsupported image. Inline data contributes only its media type.
pub fn text_only_image_text(image: &Image) -> String {
    let detail = match &image.source {
        ImageSource::Base64 { media_type, .. } => media_type,
        ImageSource::Url { url } => url,
        ImageSource::File { file_id } => file_id,
    };
    Media::Image.text(None, Some(detail))
}

/// Placeholder for an unsupported document. A supplied filename takes precedence, including the empty string.
pub fn text_only_document_text(document: &Document) -> String {
    let detail = match &document.source {
        DocumentSource::Pdf(_) => super::document::PDF,
        DocumentSource::Url(url) => url,
        DocumentSource::File(id) => id,
    };
    Media::Document.text(document.filename.as_deref(), Some(detail))
}
