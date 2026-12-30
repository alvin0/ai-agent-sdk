//! Apply a modality decision and describe the reason for a refusal.
use super::ModelInputPlan;

impl ModelInputPlan {
    pub(crate) fn projection(&self) -> Option<(bool, bool)> {
        match self {
            Self::Preserve => Some((false, false)),
            Self::ProjectImage => Some((true, false)),
            Self::ProjectDocument => Some((false, true)),
            Self::ProjectBoth => Some((true, true)),
            _ => None,
        }
    }

    #[cfg(feature = "js-glue")]
    pub(crate) fn refusal(&self) -> Option<u32> {
        match self {
            Self::InvalidImagePolicy => Some(4),
            Self::InvalidDocumentPolicy => Some(5),
            Self::RequireImage => Some(6),
            Self::RequireDocument => Some(7),
            _ => None,
        }
    }

    pub(crate) fn failure(&self, model: &str) -> (&'static str, String) {
        match self {
            Self::InvalidImagePolicy => ("INVALID_IMAGE_POLICY", "invalid image policy".into()),
            Self::InvalidDocumentPolicy => ("INVALID_DOCUMENT_POLICY", "invalid document policy".into()),
            Self::RequireImage => (
                "UNSUPPORTED_IMAGE_INPUT",
                format!("model {model} does not support required image input"),
            ),
            Self::RequireDocument => (
                "UNSUPPORTED_DOCUMENT_INPUT",
                format!("model {model} does not support required document input"),
            ),
            _ => ("Error", "Unknown rejected model input plan".into()),
        }
    }
}
