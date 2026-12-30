//! Adapt typed model input and wire output to a provider exchange.
mod budget;
mod cloud;
mod custom;
mod extension;
pub mod named;
use super::{Credential, Generation, ProviderCall, Target};
use crate::{
    model::{
        ContentBlock, FinishReason, GenerateOptions, KnownStreamChunk, ProtocolRequest, StreamChunk, ToolDefinition,
    },
    run_engine::{
        ReasoningKind,
        agent::{
            Chunk, Error, Finish, ModelRequest, ModelStream, ProviderOptions, ReasoningBlock, ReplayState, ToolSchema,
        },
    },
};
use serde_json::{Value, json};
use std::task::{Context, Poll};

/// Selects the serializer, stream decoder and credential scheme for an HTTP model.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ModelProtocol {
    /// Google Cloud Code, requiring a project and a revisioned login.
    Antigravity,
    /// OpenAI Responses with bearer authentication.
    #[cfg(feature = "wire-responses")]
    Responses,
    /// OpenAI Chat Completions with bearer authentication.
    #[cfg(feature = "wire-openai-chat-completions")]
    ChatCompletions,
    /// Anthropic Messages with an API key.
    #[cfg(feature = "wire-anthropic-messages")]
    AnthropicMessages,
    /// Gemini Interactions with an API key.
    #[cfg(feature = "wire-gemini-interactions")]
    GeminiInteractions,
}

struct Encoding {
    think_tags: Option<bool>,
    id: &'static str,
    display_name: &'static str,
    credential: Credential,
    headers: Vec<(String, String)>,
    body: String,
}

impl ModelProtocol {
    fn defaults(self) -> Value {
        match self {
            Self::Antigravity => json!({}),
            #[cfg(feature = "wire-responses")]
            Self::Responses => crate::wire::responses::default_dialect(),
            #[cfg(feature = "wire-openai-chat-completions")]
            Self::ChatCompletions => {
                let mut dialect = crate::wire::chat::default_dialect();
                if let Some(format) = dialect.get_mut("reasoningFormat") {
                    *format = crate::provider_openai::chat_reasoning_format(None);
                }
                dialect
            }
            #[cfg(feature = "wire-anthropic-messages")]
            Self::AnthropicMessages => crate::wire::anthropic::default_dialect(),
            #[cfg(feature = "wire-gemini-interactions")]
            Self::GeminiInteractions => crate::wire::gemini::default_dialect(),
        }
    }

    fn headers(self, options: &Value) -> Value {
        #[cfg(feature = "wire-anthropic-messages")]
        if self == Self::AnthropicMessages {
            return crate::wire::anthropic::headers(options);
        }
        let _ = options;
        json!({})
    }

    fn encode(
        self,
        input: &ProtocolRequest,
        dialect: &Value,
        options: Option<&ProviderOptions>,
    ) -> Result<Encoding, Error> {
        use crate::protocol_ids;
        fn invalid(error: crate::model::WireError) -> Error {
            Error::model("INVALID_REQUEST", error.to_string())
        }
        match self {
            Self::Antigravity => Err(Error::config("Antigravity requires a Cloud Code login")),
            #[cfg(feature = "wire-responses")]
            Self::Responses => {
                use crate::wire::responses;
                let body = responses::serialize(input, dialect).map_err(invalid)?;
                Ok(Encoding {
                    think_tags: None,
                    id: protocol_ids::OPENAI_RESPONSES,
                    display_name: "OpenAI",
                    credential: Credential::Bearer,
                    headers: Vec::new(),
                    body: responses::stringify(&extension::body(body, options)),
                })
            }
            #[cfg(feature = "wire-openai-chat-completions")]
            Self::ChatCompletions => {
                use crate::wire::chat;
                let body = chat::serialize(input, dialect).map_err(invalid)?;
                Ok(Encoding {
                    think_tags: dialect.get("thinkTags").and_then(Value::as_bool),
                    id: protocol_ids::OPENAI_CHAT_COMPLETIONS,
                    display_name: "OpenAI",
                    credential: Credential::Bearer,
                    headers: Vec::new(),
                    body: chat::stringify(&extension::body(body, options)),
                })
            }
            #[cfg(feature = "wire-anthropic-messages")]
            Self::AnthropicMessages => {
                use crate::wire::anthropic;
                let body = anthropic::serialize(input, dialect).map_err(invalid)?;
                Ok(Encoding {
                    think_tags: None,
                    id: protocol_ids::ANTHROPIC_MESSAGES,
                    display_name: "Anthropic",
                    credential: Credential::Header("x-api-key".into()),
                    headers: vec![("anthropic-version".into(), anthropic::VERSION.into())],
                    body: anthropic::stringify(&extension::body(body, options)),
                })
            }
            #[cfg(feature = "wire-gemini-interactions")]
            Self::GeminiInteractions => {
                use crate::wire::gemini;
                let body = gemini::serialize(input, dialect).map_err(invalid)?;
                Ok(Encoding {
                    think_tags: None,
                    id: protocol_ids::GEMINI_INTERACTIONS,
                    display_name: "Gemini",
                    credential: Credential::Header("x-goog-api-key".into()),
                    headers: Vec::new(),
                    body: gemini::stringify(&extension::body(body, options)),
                })
            }
        }
    }
}

impl ProviderCall {
    /// Encode a prepared Responses request once. The application supplies the bearer token at send time.
    #[cfg(feature = "wire-responses")]
    pub fn responses(request: ModelRequest, url: String, origin: String) -> Result<Self, Error> {
        Self::model(ModelProtocol::Responses, request, url, origin)
    }

    /// Encode the model request once and use the corresponding decoder for every attempt.
    pub fn model(
        protocol: ModelProtocol,
        mut request: ModelRequest,
        url: String,
        origin: String,
    ) -> Result<Self, Error> {
        budget::Budget::default().apply(&mut request)?;
        let input = protocol_request(&request);
        let mut wire = protocol.encode(&input, &protocol.defaults(), request.provider_options.as_deref())?;
        let mut headers = vec![
            ("content-type".into(), "application/json".into()),
            ("accept".into(), "text/event-stream".into()),
        ];
        headers.extend(wire.headers);
        wire.headers = headers;
        wire.extend_headers(request.provider_options.as_deref())?;
        Ok(Self::encoded(wire, input, request, (url, origin)))
    }

    /// Use the catalog and admitted endpoint settings of a named provider.
    pub fn named(
        provider: &named::PreparedProvider,
        mut request: ModelRequest,
        url: String,
        origin: String,
    ) -> Result<Self, Error> {
        provider.budget(&request.model)?.apply(&mut request)?;
        let input = protocol_request(&request);
        let mut wire = provider
            .protocol()
            .encode(&input, &provider.options, request.provider_options.as_deref())?;
        wire.headers = provider.headers.clone();
        if provider.bearer() {
            wire.credential = Credential::Bearer;
        }
        wire.extend_headers(request.provider_options.as_deref())?;
        Ok(Self::encoded(wire, input, request, (url, origin)))
    }

    fn encoded(wire: Encoding, input: ProtocolRequest, request: ModelRequest, (url, origin): (String, String)) -> Self {
        let generation = Generation {
            provider: request.provider,
            display_name: wire.display_name.into(),
            model: request.model,
            protocol: wire.id.into(),
            options: json!({
                "tools": input.options.tools, "outputFormat":input.options.output_format,
                "thinkTags": wire.think_tags,
            }),
        };
        let target = Target {
            url,
            origin,
            headers: wire.headers,
            credential: Some(wire.credential),
        };
        let mut call = Self::new(generation, target, wire.body);
        call.attempts = request.attempts;
        call
    }
}
fn protocol_request(input: &ModelRequest) -> ProtocolRequest {
    let options = GenerateOptions {
        model: input.model.clone(),
        messages: input.messages.iter().map(|row| row.as_ref().clone()).collect(),
        system: Some(json!(input.system)),
        tools: Some(
            input
                .tools
                .iter()
                .map(tool)
                .chain(input.native_tools.iter().map(|native| native.schema()))
                .collect(),
        ),
        tool_choice: input.tool_choice.as_ref().map(|choice| choice.wire()),
        output_format: input.output_format.as_ref().map(|format| format.wire()),
        reasoning_effort: input
            .reasoning_effort
            .as_ref()
            .map(|s| crate::model::ReasoningEffort(json!(s))),
        extra: Default::default(),
    };
    ProtocolRequest {
        options,
        max_tokens: input.max_tokens.map(Value::from),
        extra: Default::default(),
    }
}

fn tool(input: &ToolSchema) -> ToolDefinition {
    ToolDefinition {
        name: input.name.clone(),
        fields: [
            ("description".into(), json!(input.description)),
            ("parameters".into(), input.parameters.clone()),
        ]
        .into_iter()
        .collect(),
    }
}

/// Poll a host-owned source of typed provider chunks one item at a time.
pub fn model_stream(
    mut poll: impl FnMut(&mut Context<'_>) -> Poll<Option<Result<StreamChunk, Error>>> + Send + 'static,
) -> ModelStream {
    ModelStream::new(futures_util::stream::poll_fn(move |cx| {
        loop {
            let item = match std::task::ready!(poll(cx)) {
                Some(Ok(item)) => item,
                Some(Err(error)) => return Poll::Ready(Some(Err(error))),
                None => return Poll::Ready(None),
            };
            if let Some(chunk) = convert(item) {
                return Poll::Ready(Some(chunk));
            }
        }
    }))
}

fn convert(item: StreamChunk) -> Option<Result<Chunk, Error>> {
    let StreamChunk::Known(chunk) = item else { return None };
    Some(match chunk {
        KnownStreamChunk::BlockStart { index, block_type, .. } if block_type == "text" => Ok(Chunk::text_start(index)),
        KnownStreamChunk::BlockStart { index, block_type, .. } if block_type == "reasoning" => {
            Ok(Chunk::ReasoningStart(index))
        }
        KnownStreamChunk::ReasoningDelta { index, text, extra } => Ok(Chunk::ReasoningDelta {
            index,
            text,
            kind: ReasoningKind::from_chunk(extra.get("kind")),
        }),
        KnownStreamChunk::TextDelta { index, text, .. } => Ok(Chunk::delta(index, text)),
        KnownStreamChunk::BlockEnd { index, block, .. } => return end(index, block),
        KnownStreamChunk::UsageProgress { usage, .. } => Ok(Chunk::UsageProgress(usage.as_ref().into())),
        KnownStreamChunk::Usage { usage, .. } => Ok(Chunk::Usage(usage.as_ref().into())),
        KnownStreamChunk::Finish { reason, mut extra } => finish(reason).and_then(|reason| {
            let Some(raw) = extra.remove("replayState") else {
                return Ok(Chunk::Finish(reason));
            };
            let replay = serde_json::from_value::<ReplayState>(raw).map_err(|_| malformed())?;
            Ok(Chunk::FinishWithReplay { reason, replay })
        }),
        _ => return None,
    })
}

fn malformed() -> Error {
    Error::model("MALFORMED_RESPONSE", "Invalid model stream")
}

fn end(index: u32, block: ContentBlock) -> Option<Result<Chunk, Error>> {
    let field = |name: &str| block.fields.get(name).and_then(Value::as_str).ok_or_else(malformed);
    match block.kind.as_str() {
        "text" => Some(field("text").map(|text| Chunk::text_end(index, text))),
        "tool-call" => Some(raw_call(index, block)),
        "reasoning" => Some(
            ReasoningBlock::from_block(block)
                .map(|block| Chunk::ReasoningEnd { index, block })
                .ok_or_else(malformed),
        ),
        _ => None,
    }
}

fn raw_call(index: u32, mut block: ContentBlock) -> Result<Chunk, Error> {
    let mut take = |key: &str| match block.fields.remove(key) {
        Some(Value::String(value)) => Ok(value),
        _ => Err(malformed()),
    };
    Ok(Chunk::raw_call(index, take("id")?, take("name")?, take("arguments")?))
}

fn finish(reason: FinishReason) -> Result<Finish, Error> {
    match reason.kind.as_str() {
        "stop" => Ok(Finish::Stop),
        "tool-calls" => Ok(Finish::ToolCalls),
        "max-tokens" => Ok(Finish::MaxTokens),
        "aborted" => Ok(Finish::Aborted),
        "content-filter" | "content_filter" => Err(Error::model("CONTENT_FILTER", "Provider filtered the output")),
        "refusal" => Err(Error::model("REFUSAL", "Provider refused the request")),
        "pause" | "pause-turn" | "pause_turn" => Err(Error::model("PAUSE_TURN", "Provider paused the turn")),
        "error" => {
            let mut fields = reason.fields;
            let error = fields.remove("failure").filter(|row| row.get("code").is_some());
            Err(error.map_or_else(
                || Error::model("MODEL_ERROR", "Provider ended the stream with an error"),
                |failure| super::CallFailure::from(failure).into(),
            ))
        }
        _ => Err(Error::model("UNKNOWN_FINISH", "Provider sent an unknown finish reason")),
    }
}

impl super::Exchange {
    /// Drive a model operation until it settles or the caller cancels it.
    /// Cancellation wins a simultaneous completion. Dropping the operation
    /// releases its pending effects, including any unacknowledged delivery.
    pub async fn until_cancelled<T>(
        signal: &crate::run_engine::agent::Cancel,
        operation: impl Future<Output = Result<T, Error>>,
    ) -> Result<T, Error> {
        match super::super::race(signal.cancelled(), operation).await {
            Ok(reason) => Err(Error::Cancelled { reason: reason.into() }),
            Err(result) => result,
        }
    }
}

impl From<super::CallFailure> for Error {
    fn from(failure: super::CallFailure) -> Self {
        Self::Model {
            code: failure.code,
            message: failure.message,
            retryable: failure.retryable,
            retry_after: failure.retry_after,
            status: failure.status,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Error, FinishReason, finish, json};

    #[test]
    fn exceptional_endings_keep_their_meaning() {
        for (kind, expected) in [
            ("content-filter", "CONTENT_FILTER"),
            ("refusal", "REFUSAL"),
            ("pause_turn", "PAUSE_TURN"),
            ("error", "MODEL_ERROR"),
            ("custom", "UNKNOWN_FINISH"),
        ] {
            assert!(matches!(finish(FinishReason::new(kind)), Err(Error::Model {code, ..}) if code == expected));
        }
        let mut reason = FinishReason::new("error");
        let failure = json!({"code":"SERVER","message":"offline","retryable":false,"status":500});
        reason.fields.insert("failure".into(), failure);
        assert!(
            matches!(finish(reason), Err(Error::Model {code, message, status:Some(500), retryable:false, ..})
            if code == "SERVER" && message == "offline")
        );
    }
}
