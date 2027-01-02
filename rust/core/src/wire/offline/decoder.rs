//! Incremental access to the portable wire translators without an HTTP exchange.
use crate::wire::{anthropic, chat, gemini, responses};
use crate::{
    http::SseEvent,
    model::{ModelErrorCode, ProtocolRequest, StreamChunk, WireError},
};
use serde_json::Value;

enum State {
    Responses(Box<responses::Translator>),
    Chat(Box<chat::Translator>),
    Anthropic(Box<anthropic::Translator>),
    Gemini(gemini::Translator),
}

/// A fresh translator per response. A late failure follows any chunks already emitted by its event.
pub struct Decoder(Option<State>);

type Rows = Vec<Result<StreamChunk, WireError>>;

impl Decoder {
    /// Start Responses, using the request's tools and output format when present.
    pub fn responses(name: &str, request: Option<&ProtocolRequest>) -> Self {
        Self(Some(State::Responses(Box::new(responses::Translator::new(
            name, request,
        )))))
    }

    /// Start Chat Completions. Unspecified controls use the translator defaults.
    pub fn chat(name: &str, options: chat::StreamOptions) -> Self {
        Self(Some(State::Chat(Box::new(chat::Translator::new(name, options)))))
    }

    /// Start Messages. Without a request, ordinary text is expected.
    pub fn anthropic(name: &str, request: Option<&ProtocolRequest>) -> Self {
        Self(Some(State::Anthropic(Box::new(anthropic::Translator::new(
            name, request,
        )))))
    }

    /// Start Messages with an explicit schema-output setting.
    pub fn messages(name: &str, json_output: bool) -> Self {
        Self(Some(State::Anthropic(Box::new(
            anthropic::Translator::with_json_output(name, json_output),
        ))))
    }

    /// Start Gemini Interactions. No request settings are required.
    pub fn gemini(name: &str) -> Self {
        Self(Some(State::Gemini(gemini::Translator::new(name))))
    }

    /// Translate one complete SSE event. After an error no more chunks are emitted.
    pub fn push(&mut self, frame: SseEvent) -> Rows {
        let rows = match &mut self.0 {
            Some(State::Responses(stream)) => translate(stream.push(frame)),
            Some(State::Chat(stream)) => {
                let batch = stream.push(frame);
                let mut rows = translate(Ok(batch.chunks));
                rows.extend(batch.error.map(Err));
                rows
            }
            Some(State::Anthropic(stream)) => translate(stream.push(frame)),
            Some(State::Gemini(stream)) => translate(stream.push(frame)),
            None => return Vec::new(),
        };
        if rows.iter().any(Result::is_err) {
            self.0 = None;
        }
        rows
    }

    /// Flush pending blocks, usage and finish status at EOF. Dropping instead discards pending data.
    pub fn finish(self) -> Rows {
        translate(match self.0 {
            Some(State::Responses(mut stream)) => stream.finish(),
            Some(State::Chat(mut stream)) => stream.finish().map(chat::Completion::into_chunks),
            Some(State::Anthropic(mut stream)) => stream.finish(),
            Some(State::Gemini(mut stream)) => stream.finish(),
            None => return Vec::new(),
        })
    }
}

fn translate(result: Result<Vec<Value>, WireError>) -> Rows {
    match result {
        Err(e) => vec![Err(e)],
        Ok(chunks) => chunks
            .into_iter()
            .map(|chunk| {
                StreamChunk::from_wire(chunk)
                    .map_err(|e| WireError::new(ModelErrorCode::MalformedResponse, e.to_string()))
            })
            .collect(),
    }
}
