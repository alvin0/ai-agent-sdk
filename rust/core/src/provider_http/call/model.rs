//! Adapt typed model input and wire output to a Responses exchange.
use super::{Credential, Generation, ProviderCall, Target};
use crate::{
    model::{
        ContentBlock, FinishReason, GenerateOptions, KnownStreamChunk, OutputFormat, ProtocolRequest, StreamChunk,
        ToolChoice, ToolDefinition,
    },
    run_engine::agent::{Chunk, Error, Finish, ModelRequest, ModelStream, ToolSchema},
    wire::responses,
};
use serde_json::{Value, json};
use std::task::{Context, Poll};

impl ProviderCall {
    /// Encode a prepared Responses request once. The application supplies the bearer token at send time.
    pub fn responses(request: ModelRequest, url: String, origin: String) -> Result<Self, Error> {
        let dialect = responses::default_dialect();
        let input = protocol_request(&request);
        let body = responses::serialize(&input, &dialect)
            .map_err(|error| Error::model("INVALID_REQUEST", error.to_string()))?;
        let generation = Generation {
            provider: request.provider,
            display_name: "OpenAI".into(),
            model: request.model,
            protocol: crate::protocol_ids::OPENAI_RESPONSES.into(),
            options: json!({"tools": input.options.tools, "outputFormat":input.options.output_format}),
        };
        let target = Target {
            url,
            origin,
            headers: vec![
                ("content-type".into(), "application/json".into()),
                ("accept".into(), "text/event-stream".into()),
            ],
            credential: Some(Credential::Bearer),
        };
        Ok(Self::new(generation, target, responses::stringify(&body)))
    }
}

fn protocol_request(input: &ModelRequest) -> ProtocolRequest {
    let options = GenerateOptions {
        model: input.model.clone(),
        messages: input.messages.iter().map(|row| row.as_ref().clone()).collect(),
        system: Some(json!(input.system)),
        tools: Some(input.tools.iter().map(tool).collect()),
        tool_choice: input.tool_choice.map(|choice| ToolChoice::Mode(choice.kind().into())),
        output_format: input.output_format.map(|_| OutputFormat {
            kind: "text".into(),
            fields: Default::default(),
        }),
        reasoning_effort: None,
        extra: Default::default(),
    };
    ProtocolRequest {
        options,
        max_tokens: None,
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
        KnownStreamChunk::TextDelta { index, text, .. } => Ok(Chunk::delta(index, text)),
        KnownStreamChunk::BlockEnd { index, block, .. } => return end(index, block),
        KnownStreamChunk::Usage { usage, .. } => Ok(Chunk::Usage(usage.as_ref().into())),
        KnownStreamChunk::Finish { reason, .. } => finish(reason),
        _ => return None,
    })
}

fn malformed() -> Error {
    Error::model("MALFORMED_RESPONSE", "Invalid model stream")
}

fn end(index: u32, block: ContentBlock) -> Option<Result<Chunk, Error>> {
    let field = |name: &str| block.fields.get(name).and_then(Value::as_str).ok_or_else(malformed);
    let call = || {
        let args = serde_json::from_str(field("arguments")?).map_err(|_| malformed())?;
        Ok(Chunk::tool_call(index, field("id")?, field("name")?, args))
    };
    match block.kind.as_str() {
        "text" => Some(field("text").map(|text| Chunk::text_end(index, text))),
        "tool-call" => Some(call()),
        _ => None,
    }
}

fn finish(reason: FinishReason) -> Result<Chunk, Error> {
    match reason.kind.as_str() {
        "stop" => Ok(Chunk::Finish(Finish::Stop)),
        "tool-calls" => Ok(Chunk::Finish(Finish::ToolCalls)),
        "max-tokens" => Ok(Chunk::Finish(Finish::MaxTokens)),
        "aborted" => Ok(Chunk::Finish(Finish::Aborted)),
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
