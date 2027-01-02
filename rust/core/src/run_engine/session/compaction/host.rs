//! The host resolves model metadata and prepares one stream. Selection,
//! replay shape and admission stay with the session's compaction attempt.
use super::{
    CompactionTrigger, Fault, JsonSession, Message, ModelFailure, Request, WireFault, encode, invalid_plan, selection,
};
use crate::run_engine::message_id::message_id;
use crate::{
    js_json_utf16,
    memory::summary_policy::{self, target},
    model::ContentBlock,
    run_engine::{
        compaction_replay::{Projection, Replay, text_block},
        history_pairing,
        wire::encoded_bytes,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, value::RawValue};
use std::borrow::Cow;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SummaryRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<f64>,
    messages: Box<RawValue>,
    request: Options,
    include_tools: bool,
    tool_choice: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Options {
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<String>,
}

// Serialize in createMessage / createUserMessage insertion order. A source
// from a model never carries replay state into a different summarizer.
#[derive(Serialize)]
#[serde(untagged)]
enum Item<'a> {
    Replay {
        role: &'a str,
        source: Cow<'a, Value>,
        content: Vec<ContentBlock>,
        id: String,
    },
    Instruction {
        source: Value,
        content: [ContentBlock; 1],
        role: &'static str,
        id: String,
    },
}

impl Item<'_> {
    fn message(self) -> std::sync::Arc<Message> {
        let (role, source, content, id) = match self {
            Self::Replay {
                role,
                source,
                content,
                id,
            } => (role, source.into_owned(), content, id),
            Self::Instruction {
                role,
                source,
                content,
                id,
            } => (role, source, Vec::from(content), id),
        };
        Message {
            role: role.to_owned(),
            content,
            extra: crate::model::ExtraFields::from_iter([("source".into(), source), ("id".into(), Value::String(id))]),
        }
        .into()
    }
}

impl SummaryRequest {
    pub(super) fn native(
        selected: &[&std::sync::Arc<Message>],
        request: &Request,
        instructions: String,
    ) -> Result<crate::run_engine::Messages, WireFault> {
        Self::items(selected, request, instructions, |items| {
            Ok(items.into_iter().map(Item::message).collect())
        })
    }

    fn items<T>(
        selected: &[&std::sync::Arc<Message>],
        request: &Request,
        instructions: String,
        finish: impl FnOnce(Vec<Item<'_>>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let normalized = history_pairing::normalize(selected).map_err(|_| invalid_plan())?;
        let mut replay = Replay::new(request.max_summary_input_chars, request.max_summary_request_chars);
        let mut items = Vec::with_capacity(normalized.len() + 1);
        for (index, message) in normalized.iter().enumerate() {
            let source = message.extra.get("source").ok_or_else(invalid_plan)?;
            let source = if source
                .get("kind")
                .and_then(Value::as_str)
                .is_some_and(Projection::strip_source)
            {
                Cow::Owned(json!({"kind":"model","provider":source.get("provider"),"model":source.get("model")}))
            } else {
                Cow::Borrowed(source)
            };
            items.push(Item::Replay {
                role: &message.role,
                source,
                content: replay.content(message)?,
                id: message_id(&request.id, &format!("replay:{index}")),
            });
        }
        items.push(Item::Instruction {
            source: json!({"kind":"app","producer":summary_policy::PRODUCER}),
            content: [text_block(
                summary_policy::handoff(
                    crate::memory::compaction_text::COMPACTION_INSTRUCTION.to_owned(),
                    (!instructions.is_empty()).then_some(instructions),
                    str::to_owned,
                )
                .concat(),
            )],
            role: "user",
            id: message_id(&request.id, "instructions"),
        });
        finish(items)
    }

    pub(super) fn new(
        selected: &[&std::sync::Arc<Message>],
        request: &Request,
        instructions: String,
    ) -> Result<Self, WireFault> {
        let messages = Self::items(selected, request, instructions, |items| {
            serde_json::value::to_raw_value(&items).map_err(WireFault::Output)
        })?;
        Ok(Self {
            max_tokens: request.generation.as_ref().map(selection::SummaryLimits::maximum),
            messages,
            request: Options {
                system: request.system.clone().filter(|s| !s.is_empty()),
            },
            include_tools: !request.tools.is_empty(),
            tool_choice: summary_policy::TOOL_CHOICE,
        })
    }
    pub(super) fn width(&self) -> usize {
        let raw = self.messages.get();
        if raw.contains(js_json_utf16::MARKER) {
            encoded_bytes(&js_json_utf16::decode_with(raw.to_owned(), true))
        } else {
            encoded_bytes(raw)
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Routing {
    provider: String,
    model: String,
    summarization_provider: Option<String>,
    summarization_model: Option<String>,
    summarization_effort: Option<String>,
    trigger: CompactionTrigger,
    report: bool,
    observed: bool,
    teardown: String,
    #[serde(default)]
    bytes: u64,
    #[serde(default)]
    chunks: u64,
    #[serde(default)]
    missing: bool,
    #[serde(default)]
    limited: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Route<'a> {
    window: Window,
    id: String,
    skip: bool,
    remember: bool,
    provider: &'a str,
    model: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<String>,
    collect: bool,
    collect_cleanup: bool,
    teardown: (String, &'static str),
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Window {
    size: u32,
    read_bytes: u64,
    read_chunks: u64,
}

#[derive(Deserialize)]
pub(super) struct Late {
    name: Option<String>,
    code: Option<String>,
    parent: bool,
    limit: String,
}

impl super::CompactionDecision {
    pub(crate) fn model_timeout(limit: impl std::fmt::Display) -> (&'static str, String) {
        (
            "MODEL_TIMEOUT",
            format!("compaction model operation exceeded {limit}ms"),
        )
    }
}

impl Late {
    pub(super) fn diagnostic(&self) -> Result<String, WireFault> {
        if !super::CompactionDecision::local_timeout(
            self.name.as_deref() == Some("TimeoutError"),
            || Ok::<_, WireFault>(self.parent),
            |code| Ok(self.code.as_deref() == Some(code)),
        )? {
            return Ok(String::from("null"));
        }
        let (code, message) = super::CompactionDecision::model_timeout(&self.limit);
        encode(&serde_json::json!({"message":message,"code":code}))
    }
}

impl Routing {
    pub(super) fn resolve(self, seed: &str) -> Result<String, WireFault> {
        let provider = target(self.summarization_provider.as_ref(), || &self.provider);
        let model = target(self.summarization_model.as_ref(), || &self.model);
        encode(&Route {
            // Through the first refused chunk. Reading further can commit usage before cancellation.
            window: Window {
                size: 32,
                read_bytes: self.bytes.saturating_add(1),
                read_chunks: self.chunks.saturating_add(1),
            },
            id: crate::run_engine::trace::compaction_id(seed),
            // No known budget means no pressure threshold, unless the caller supplied a limit.
            skip: self.missing && !self.limited && self.trigger == CompactionTrigger::Pressure,
            remember: self.missing && super::CompactionDecision::remember_budget(self.missing, self.limited),
            provider,
            model,
            reasoning_effort: self.summarization_effort,
            collect: self.trigger != CompactionTrigger::Manual || self.report,
            collect_cleanup: self.trigger != CompactionTrigger::Manual || self.report || self.observed,
            teardown: (
                format!(
                    "compaction model stream ignored cancellation for more than {}ms",
                    self.teardown
                ),
                "MODEL_TEARDOWN_TIMEOUT",
            ),
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Prepared {
    // JSON.stringify of the prepared request with [] in the messages slot.
    envelope: Box<RawValue>,
}

impl JsonSession {
    pub(super) fn admit_prepared(
        &self,
        id: &str,
        input: Prepared,
        (owner, stamp): (Option<super::SummaryOwner<'_>>, &super::Stamp),
    ) -> Result<String, WireFault> {
        let active = self
            .compaction
            .as_ref()
            .filter(|a| a.attempt.id == id)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let envelope = js_json_utf16::decode_with(input.envelope.get().to_owned(), true);
        let bytes = envelope.len().saturating_sub(2).saturating_add(active.request_bytes);
        encode(&active.admit_summary(bytes, owner, stamp)?)
    }
}

impl super::ActiveCompaction {
    pub(super) fn admit_summary(
        &self,
        bytes: usize,
        owner: Option<super::SummaryOwner<'_>>,
        stamp: &super::Stamp,
    ) -> Result<Option<ModelFailure>, WireFault> {
        let failure = self.request_error(bytes)?;
        if failure.is_none()
            && let Some(owner) = owner
        {
            owner.requested(stamp);
        }
        Ok(failure)
    }

    pub(super) fn request_error(&self, bytes: usize) -> Result<Option<ModelFailure>, WireFault> {
        let limit = self.request_limit.ok_or(WireFault::Run(Fault::CompletionOrder))?;
        Ok((!matches!(u64::try_from(bytes), Ok(n) if n <= limit)).then(|| {
            ModelFailure::local(
                "MODEL_REQUEST_TOO_LARGE",
                format!("compaction summary request exceeds the {limit}-byte limit"),
            )
        }))
    }
}

#[derive(Serialize)]
pub(super) struct Failure {
    #[serde(rename = "typeError", skip_serializing_if = "std::ops::Not::not")]
    pub(super) type_error: bool,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) code: Option<String>,
}

impl From<ModelFailure> for Failure {
    fn from(failure: ModelFailure) -> Self {
        Self {
            type_error: false,
            message: failure.message,
            code: (failure.code != "COMPACTION_FAILED").then_some(failure.code),
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Setting {
    Disabled(bool),
    Enabled(serde::de::IgnoredAny),
}

impl Setting {
    pub(super) fn admit(&self) -> Result<String, WireFault> {
        match self {
            Self::Disabled(false) => encode(&false),
            Self::Enabled(_) => encode(&json!({"trigger":"manual","owner":"agent-run"})),
            Self::Disabled(true) => Err(WireFault::Run(Fault::InvalidConfig)),
        }
    }
}
