//! Inline PDF data and references understood by model adapters.
use crate::model::{ContentBlock, ExtraFields};
use serde::Serialize;
use serde_json::{Value, json};

pub(super) const PDF: &str = "application/pdf";

/// Location of a document. The SDK does not fetch remote sources.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum DocumentSource {
    /// Base64 PDF data without a data URL prefix.
    Pdf(String),
    /// URL resolved by the provider.
    Url(String),
    /// Identifier of a file already uploaded to the provider.
    File(String),
}

impl DocumentSource {
    /// The source discriminator written to model requests.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Pdf(_) => "base64",
            Self::Url(_) => "url",
            Self::File(_) => "file",
        }
    }

    /// Only inline documents declare a media type. Currently PDF is the only inline format.
    pub const fn media_type(&self) -> Option<&'static str> {
        if matches!(self, Self::Pdf(_)) { Some(PDF) } else { None }
    }
}

impl Serialize for DocumentSource {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let value = match self {
            Self::Pdf(data) => json!({"kind":self.kind(), "mediaType":PDF, "data":data}),
            Self::Url(url) => json!({"kind":self.kind(), "url":url}),
            Self::File(id) => json!({"kind":self.kind(),"fileId":id}),
        };
        value.serialize(serializer)
    }
}

/// One input document with optional metadata. All metadata is omitted by default.
#[derive(Clone, Debug)]
pub struct Document {
    /// PDF data or a remote reference.
    pub source: DocumentSource,
    /// Filename for the provider and for the text placeholder.
    pub filename: Option<String>,
    /// Document title.
    pub title: Option<String>,
    /// Additional context describing this document.
    pub context: Option<String>,
    /// Positive page count, when known.
    pub pages: Option<u32>,
    /// Request document citations. None uses the provider default.
    pub citations: Option<bool>,
}

impl Document {
    /// Use a source without any additional metadata.
    pub fn new(source: DocumentSource) -> Self {
        Self {
            source,
            filename: None,
            title: None,
            context: None,
            pages: None,
            citations: None,
        }
    }

    /// Inline a base64-encoded PDF. The caller supplies the base64 encoding.
    pub fn pdf(data: impl Into<String>) -> Self {
        Self::new(DocumentSource::Pdf(data.into()))
    }

    /// Refer to a remote URL without fetching it.
    pub fn url(url: impl Into<String>) -> Self {
        Self::new(DocumentSource::Url(url.into()))
    }

    /// Refer to a file already held by the provider.
    pub fn file(id: impl Into<String>) -> Self {
        Self::new(DocumentSource::File(id.into()))
    }
}

impl From<Document> for ContentBlock {
    fn from(document: Document) -> Self {
        let mut fields = ExtraFields::from_iter([("source".into(), json!(document.source))]);
        for (key, value) in [
            ("filename", document.filename.map(Value::from)),
            ("title", document.title.map(Value::from)),
            ("context", document.context.map(Value::from)),
            ("pages", document.pages.map(Value::from)),
            ("citations", document.citations.map(Value::from)),
        ] {
            if let Some(value) = value {
                fields.insert(key.into(), value);
            }
        }
        Self {
            kind: "document".into(),
            fields,
        }
    }
}
