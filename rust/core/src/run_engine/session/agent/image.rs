//! Image blocks carried by a model or a caller.
use crate::model::{ContentBlock, ExtraFields};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Supported inline image types. [Image::base64] also accepts a provider-specific MIME string.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageMediaType {
    /// JPEG.
    Jpeg,
    /// PNG.
    Png,
    /// GIF.
    Gif,
    /// WebP.
    Webp,
}

impl From<ImageMediaType> for String {
    fn from(value: ImageMediaType) -> Self {
        match value {
            ImageMediaType::Jpeg => "image/jpeg",
            ImageMediaType::Png => "image/png",
            ImageMediaType::Gif => "image/gif",
            ImageMediaType::Webp => "image/webp",
        }
        .into()
    }
}

/// Where to find an image. This SDK never downloads a URL or opens a provider file ID.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum ImageSource {
    /// Inline bytes encoded without a data URL prefix.
    Base64 {
        /// Image MIME type, such as image/png.
        media_type: String,
        /// Base64 representation of the image.
        data: String,
    },
    /// An image available at an external address.
    Url {
        /// Address sent to the provider unchanged.
        url: String,
    },
    /// An image already uploaded to the provider.
    File {
        /// Provider's opaque file identifier.
        file_id: String,
    },
}

impl ImageSource {
    /// The source discriminator written to model requests.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Base64 { .. } => "base64",
            Self::Url { .. } => "url",
            Self::File { .. } => "file",
        }
    }
}

/// Level of image detail requested from a model. Omission leaves this to the provider.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ImageDetail {
    /// Let the model choose.
    Auto,
    /// Request lower resolution.
    Low,
    /// Request higher resolution.
    High,
    /// Request the original resolution.
    Original,
}

/// An image supplied as part of a message or a model completion.
#[derive(Clone, Debug)]
pub struct Image {
    /// The inline data or reference.
    pub source: ImageSource,
    /// Provider detail preference, omitted by default.
    pub detail: Option<ImageDetail>,
}

impl Image {
    /// Use an image source with no detail preference.
    pub const fn new(source: ImageSource) -> Self {
        Self { source, detail: None }
    }

    /// An inline image with no detail preference. The caller supplies the base64 encoding.
    pub fn base64(media_type: impl Into<String>, data: impl Into<String>) -> Self {
        Self::new(ImageSource::Base64 {
            media_type: media_type.into(),
            data: data.into(),
        })
    }

    /// An image URL passed to the provider unchanged, without a detail preference.
    pub fn url(url: impl Into<String>) -> Self {
        Self::new(ImageSource::Url { url: url.into() })
    }

    /// An image already uploaded to the provider, without a detail preference.
    pub fn file(id: impl Into<String>) -> Self {
        Self::new(ImageSource::File { file_id: id.into() })
    }

    /// Set a detail preference. By default the provider receives no detail field.
    pub const fn detail(mut self, detail: ImageDetail) -> Self {
        self.detail = Some(detail);
        self
    }
}

impl From<Image> for ContentBlock {
    fn from(image: Image) -> Self {
        let mut fields = ExtraFields::new();
        fields.insert("source".into(), json!(image.source));
        if let Some(detail) = image.detail {
            fields.insert("detail".into(), json!(detail));
        }
        Self {
            kind: "image".into(),
            fields,
        }
    }
}
