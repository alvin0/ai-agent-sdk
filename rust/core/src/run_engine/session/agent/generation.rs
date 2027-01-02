//! Optional model request settings, including tools executed by the provider.
use crate::model::ToolDefinition;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// Optional sampling controls forwarded without substituting provider defaults.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sampling {
    /// Sampling temperature. Omitted by default. Zero is an explicit request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// Nucleus sampling probability. Omitted by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_p: Option<f64>,
    /// Stop sequences in caller order. None leaves the provider default in effect.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop: Option<std::sync::Arc<[String]>>,
}

impl Sampling {
    /// Write supplied controls into the offline or HTTP request without changing omitted fields.
    pub fn apply_to(&self, options: &mut crate::model::GenerateOptions) {
        if let Some(value) = self.temperature {
            options.extra.insert("temperature".into(), json!(value));
        }
        if let Some(value) = self.top_p {
            options.extra.insert("topP".into(), json!(value));
        }
        if let Some(value) = &self.stop {
            options.extra.insert("stop".into(), json!(value));
        }
    }
}

/// Provider-specific HTTP extensions. Empty by default.
#[derive(Clone, Debug, Default, Serialize)]
pub struct ProviderOptions {
    /// Public request headers. Reserved transport and authentication names are rejected.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// JSON body overrides. Null removes a field. Empty by default.
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub body: Map<String, Value>,
}

/// A provider operation. These names are independent of host tool registrations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NativeToolName {
    /// Search for information on the web.
    WebSearch,
    /// Generate an image.
    ImageGeneration,
}

impl NativeToolName {
    /// Stable protocol-independent name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::WebSearch => "web-search",
            Self::ImageGeneration => "image-generation",
        }
    }
}

/// A tool executed directly by the provider. None are enabled by default.
#[derive(Clone, Debug)]
pub enum NativeTool {
    /// Search with optional filtering.
    WebSearch(WebSearch),
    /// Generate images with optional rendering preferences.
    ImageGeneration(ImageGeneration),
}

impl NativeTool {
    /// Operation advertised to the model.
    pub fn name(&self) -> NativeToolName {
        match self {
            Self::WebSearch(_) => NativeToolName::WebSearch,
            Self::ImageGeneration(_) => NativeToolName::ImageGeneration,
        }
    }

    pub(crate) fn schema(&self) -> ToolDefinition {
        let settings = match self {
            Self::WebSearch(options) => json!(options),
            Self::ImageGeneration(options) => json!(options),
        };
        let mut fields = match settings {
            Value::Object(fields) => fields,
            _ => Map::new(),
        };
        fields.insert("type".into(), "native".into());
        ToolDefinition {
            name: self.name().name().into(),
            fields,
        }
    }
}

impl Serialize for NativeTool {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.schema().serialize(serializer)
    }
}

/// Approximate search location. No location is supplied by default.
#[derive(Clone, Debug, Default, Serialize)]
pub struct WebSearchLocation {
    /// City, omitted by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    /// Region, omitted by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    /// Country, omitted by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// Time zone, omitted by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
}

/// Provider search settings, all optional.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSearch {
    /// Search context budget. Defaults to the provider's choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_context_size: Option<SearchSize>,
    /// Include only these domains. No filter by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_domains: Option<Vec<String>>,
    /// Exclude these domains. No filter by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked_domains: Option<Vec<String>>,
    /// Approximate location. None by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_location: Option<WebSearchLocation>,
    /// Maximum uses. The provider sets the default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_uses: Option<u32>,
    /// Result types. Defaults to text only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_content_types: Option<Vec<SearchContent>>,
}

/// Context to allocate to search results. Omit for the provider's default.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchSize {
    /// Minimal context.
    Low,
    /// Intermediate context.
    Medium,
    /// Most context.
    High,
}

/// Search result content. Text only by default.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchContent {
    /// Text results.
    Text,
    /// Image results on supporting models.
    Image,
}

/// Image settings. Unset fields defer to the provider.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageGeneration {
    /// Output size, unspecified by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<ImageSize>,
    /// Quality, unspecified by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<ImageQuality>,
    /// File format, unspecified by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<ImageFormat>,
    /// Background, unspecified by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<ImageBackground>,
    /// Number of progressive previews to request. Omitted by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partial_images: Option<u32>,
}

/// Output size in pixels. Omit to use the provider's default.
#[derive(Clone, Copy, Debug, Serialize)]
pub enum ImageSize {
    /// Let the model choose.
    #[serde(rename = "auto")]
    Auto,
    /// 1024 by 1024.
    #[serde(rename = "1024x1024")]
    Square,
    /// 1536 by 1024.
    #[serde(rename = "1536x1024")]
    Landscape,
    /// 1024 by 1536.
    #[serde(rename = "1024x1536")]
    Portrait,
}

/// Rendering quality. Omit to use the provider's default.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageQuality {
    /// Let the model choose.
    Auto,
    /// Low quality.
    Low,
    /// Medium quality.
    Medium,
    /// High quality.
    High,
}

/// Image encoding. Omit to use the provider's default.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    /// PNG.
    Png,
    /// JPEG.
    Jpeg,
    /// WebP.
    Webp,
}

/// Background preference. Omit to use the provider's default.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageBackground {
    /// Let the model choose.
    Auto,
    /// Include transparency.
    Transparent,
    /// Render an opaque image.
    Opaque,
}

/// Tool availability facts consumed by the same admission step as a binding start.
#[derive(Clone, Copy)]
pub(in crate::run_engine::session) struct RequestSettings {
    pub(super) strict: crate::run_engine::model_modality::StrictInput,
    pub(super) structured: bool,
    pub(super) validate: bool,
    pub(super) native: bool,
    pub(super) disabled: bool,
}

impl From<&super::Definition> for RequestSettings {
    fn from(definition: &super::Definition) -> Self {
        Self {
            structured: definition
                .output_format
                .as_ref()
                .is_some_and(super::OutputFormat::structured),
            strict: Default::default(),
            validate: false,
            native: !definition.native_tools.is_empty(),
            disabled: matches!(definition.tool_choice, Some(super::ToolChoice::None)),
        }
    }
}

use crate::agent_definition::capabilities;
use crate::composition::native_tools;

fn invalid() -> super::Error {
    super::Error::Tool {
        code: native_tools::NATIVE_CODE.into(),
        message: native_tools::NATIVE_MESSAGE.into(),
    }
}

impl super::Definition {
    pub(super) fn check_selection(&self, mut names: std::collections::HashSet<&str>) -> Result<(), super::Error> {
        if self.native_tools.len() > usize::from(native_tools::NATIVE_LIMIT) {
            return Err(invalid());
        }
        if !self.tool_choice.as_ref().is_none_or(native_tools::valid_choice) {
            return Err(invalid());
        }
        for tool in self.native_tools.iter() {
            if !native_tools::valid_tool(tool) {
                return Err(invalid());
            }
            if !names.insert(tool.name().name()) {
                return Err(super::Error::Tool {
                    code: capabilities::TOOL_CONFLICT.into(),
                    message: capabilities::CONFLICT_MESSAGE.into(),
                });
            }
        }
        Ok(())
    }
}
