//! Measure the same stage projection that the application model will receive.
use super::{Cancel, Error, InputPolicy, ModelRequest, RequestTemplate};
use crate::run_engine::{Messages, ModelStage, model_request_limit::Limit, wire};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Descriptor<'a> {
    #[serde(flatten)]
    sampling: &'a super::Sampling,
    provider: &'a str,
    model: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    context_window: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_format: Option<&'a super::OutputFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<&'a super::ToolChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider_options: Option<&'a super::ProviderOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Schemas<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image_policy: Option<InputPolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    document_policy: Option<InputPolicy>,
    messages: [(); 0],
}

struct Schemas<'a>(&'a ModelRequest);

impl Serialize for Schemas<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut tools = serializer.serialize_seq(Some(self.0.tools.len() + self.0.native_tools.len()))?;
        for tool in &*self.0.tools {
            tools.serialize_element(tool)?;
        }
        for native in &*self.0.native_tools {
            tools.serialize_element(native)?;
        }
        tools.end()
    }
}

impl RequestTemplate {
    fn bytes(&self, stage: ModelStage) -> Result<u64, Error> {
        let request = self.request(stage, Messages::default(), Cancel::new());
        let tools = !request.tools.is_empty() || !request.native_tools.is_empty();
        let descriptor = Descriptor {
            sampling: &request.sampling,
            provider: &request.provider,
            model: &request.model,
            context_window: request.context_window,
            max_tokens: request.max_tokens,
            reasoning_effort: request.reasoning_effort.as_deref(),
            system: (!request.system.is_empty()).then_some(&request.system),
            output_format: request.output_format.as_ref(),
            tool_choice: request.tool_choice.as_ref(),
            provider_options: request.provider_options.as_deref(),
            tools: tools.then_some(Schemas(&request)),
            image_policy: (self.image_policy == InputPolicy::Strict).then_some(self.image_policy),
            document_policy: (self.document_policy == InputPolicy::Strict).then_some(self.document_policy),
            messages: [],
        };
        u64::try_from(wire::message_bytes(&descriptor)?).map_err(|_| Error::config("model request too large"))
    }

    pub(in crate::run_engine::session) fn request_limit(&self) -> Result<Option<Limit>, Error> {
        self.definition
            .limits
            .model_request_bytes
            .map(|maximum| Limit::measure(maximum, |stage| self.bytes(stage)))
            .transpose()
    }
}
