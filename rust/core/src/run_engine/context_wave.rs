//! Retain model-visible context and publish one callback in existing resolve order.
mod programs;
mod retired_programs;
mod scan;
#[cfg(test)]
mod tests;
use super::{AgentRun, Effect, Fault, HistoryEvent, Phase, Step, protocol::HistoryTarget, report::Status};
use crate::{
    agent_definition::context_constants::{CONTEXT_SECTION_PRODUCER_PREFIX, MAX_CONTEXT_SECTION_TEXT_BYTES},
    model::{ContentBlock, ExtraFields, Message},
};
use scan::{scan, section_message};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
/// A registered section name and its optional retraction text.
pub struct Registration {
    #[serde(default = "anonymous")]
    pub(super) id: String,
    pub(super) retraction_text: Option<String>,
}

// Template interpolation of an absent host id produced this name.
fn anonymous() -> String {
    "undefined".to_owned()
}

#[derive(Clone, Default)]
pub(super) struct Catalog(Arc<[Registration]>);

impl Catalog {
    pub(super) fn new(registrations: Vec<Registration>) -> Result<Self, Fault> {
        let mut identifiers = std::collections::BTreeSet::new();
        u32::try_from(registrations.len()).map_err(|_| Fault::IdExhausted)?;
        for registration in &registrations {
            let valid = registration.id.split('-').all(|part| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
            });
            if !valid || !identifiers.insert(registration.id.as_str()) {
                return Err(Fault::InvalidConfig);
            }
        }
        Ok(Self(registrations.into()))
    }

    pub(super) fn open(&self, history: &[Arc<Message>]) -> Option<ContextWave> {
        let programs = retired_programs::sections(history, &self.0);
        if self.0.is_empty() && programs.is_empty() {
            return None;
        }
        Some(ContextWave {
            catalog: self.clone(),
            nodes: scan(history),
            retired: retired_programs::find(history, &programs),
            programs,
            next: 0,
            touches: vec![],
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Contents {
    /// Stable revision supplied by the resolver.
    pub revision: String,
    /// Text to include in model input.
    pub text: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Reply {
    Set {
        state: Contents,
    },
    Retract,
    Unchanged {
        /// What the resolver threw. The run goes on with the section as it was.
        #[serde(default)]
        failure: Option<super::failure_span::Diagnostic>,
    },
}

impl Reply {
    pub(super) fn status(&self) -> Status {
        match self {
            Self::Unchanged { failure: Some(_) } => Status::Error,
            _ => Status::Success,
        }
    }

    pub(super) fn failure(&self) -> Option<&super::FailureDiagnostic> {
        match self {
            Self::Unchanged { failure } => failure.as_ref(),
            Self::Set { .. } | Self::Retract => None,
        }
    }

    pub(super) fn code(&self) -> Option<&str> {
        self.failure()?.code()
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Touch {
    /// Registered tool name.
    pub tool_name: String,
    /// Unmodified provider arguments.
    pub raw_arguments: String,
    /// True for a failed tool call.
    pub failed: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    #[serde(skip)]
    pub(super) name: Arc<str>,
    pub(super) section: u32,
    pub(super) step: u32,
    pub(super) current: Option<Contents>,
    // Adopt a visible row without exposing it as a current resolver state.
    #[serde(skip_serializing_if = "Option::is_none")]
    adoption_text: Option<String>,
    max_text_bytes: f64,
    pub(super) touches: Vec<Touch>,
}

struct Node {
    id: String,
    text: String,
    revision: Option<String>,
    retracted: bool,
}

pub(super) struct ContextWave {
    catalog: Catalog,
    nodes: BTreeMap<String, Node>,
    next: usize,
    touches: Vec<Touch>,
    /// The program sections of earlier turns.
    programs: Vec<String>,
    retired: Vec<retired_programs::Tombstone>,
}

struct Write {
    producer: String,
    prior: Option<String>,
    id: String,
    text: String,
}

impl ContextWave {
    pub(super) fn restart(&mut self) {
        self.next = 0;
    }

    pub(super) fn refresh(&mut self, history: &[Arc<Message>]) {
        let mut current = scan(history);
        for (name, node) in &mut current {
            if let Some(prior) = self.nodes.remove(name).filter(|prior| prior.id == node.id) {
                node.revision = prior.revision;
                node.retracted = prior.retracted;
            }
        }
        self.nodes = current;
    }

    fn program_write(&mut self, name: &str, receipt: Reply, id: String) -> Option<Write> {
        let registration = Registration {
            id: super::program::context::section_name(name),
            retraction_text: None,
        };
        Self::write(&mut self.nodes, &registration, receipt, || id)
    }

    fn request(&mut self, steps: u32) -> Result<Option<Request>, Fault> {
        let Some(registration) = self.catalog.0.get(self.next) else {
            self.touches.clear();
            return Ok(None);
        };
        let current = self.nodes.get(&registration.id).and_then(|node| {
            let revision = node.revision.as_ref()?.clone();
            Some(Contents {
                revision,
                text: node.text.clone(),
            })
        });
        let adoption_text = self
            .nodes
            .get(&registration.id)
            .filter(|node| !node.retracted && node.revision.is_none())
            .map(|node| node.text.clone());
        Ok(Some(Request {
            name: format!("context-section:{}", registration.id).into(),
            adoption_text,
            max_text_bytes: f64::from(MAX_CONTEXT_SECTION_TEXT_BYTES),
            section: u32::try_from(self.next).map_err(|_| Fault::IdExhausted)?,
            step: steps.saturating_sub(1),
            current,
            touches: self.touches.clone(),
        }))
    }

    fn accept(&mut self, receipt: Reply, id: impl FnOnce() -> String) -> Result<Option<Write>, Fault> {
        let registration = self.catalog.0.get(self.next).ok_or(Fault::CompletionOrder)?;
        self.next = self.next.checked_add(1).ok_or(Fault::IdExhausted)?;
        Ok(Self::write(&mut self.nodes, registration, receipt, id))
    }

    fn write(
        nodes: &mut BTreeMap<String, Node>,
        registration: &Registration,
        receipt: Reply,
        id: impl FnOnce() -> String,
    ) -> Option<Write> {
        let prior = nodes.get_mut(&registration.id);
        let (text, revision) = change(registration, prior, receipt)?;
        let node = Node {
            id: id(),
            text,
            retracted: revision.is_none(),
            revision,
        };
        let previous = nodes.insert(registration.id.clone(), node);
        let node = nodes.get(&registration.id)?;
        Some(Write {
            producer: format!("{CONTEXT_SECTION_PRODUCER_PREFIX}{}", registration.id),
            prior: previous.map(|previous| previous.id),
            id: node.id.clone(),
            text: node.text.clone(),
        })
    }
}

fn change(registration: &Registration, prior: Option<&mut Node>, receipt: Reply) -> Option<(String, Option<String>)> {
    match receipt {
        Reply::Unchanged { .. } => None,
        Reply::Set {
            state: Contents { text, revision },
        } => {
            if let Some(node) = prior.filter(|node| !node.retracted) {
                if node.revision.as_deref() == Some(&revision) {
                    return None;
                }
                if node.text == text {
                    node.revision = Some(revision);
                    return None;
                }
            }
            let bytes = crate::js_json_utf16::text_size(&text).1;
            let below_ceiling = u32::try_from(bytes).is_ok_and(|bytes| bytes <= MAX_CONTEXT_SECTION_TEXT_BYTES);
            below_ceiling.then_some((text, Some(revision)))
        }
        Reply::Retract => {
            let node = prior.filter(|node| !node.retracted)?;
            let text = registration
                .retraction_text
                .clone()
                .unwrap_or_else(|| retired_programs::text(&registration.id));
            if node.text == text {
                node.retracted = true;
                node.revision = None;
                return None;
            }
            Some((text, None))
        }
    }
}

impl AgentRun {
    pub(super) fn refresh_context_history(&mut self) {
        if let Some(context) = &mut self.context {
            context.refresh(&self.history);
        }
    }

    pub(super) fn resolve_context(&mut self, step: &mut Step) -> Result<(), Fault> {
        // An answer without tools keeps the sections that the last step with tools has seen.
        if self.answers_only() {
            return self.dispatch_program_context(step);
        }
        if let Some(context) = &mut self.context {
            context.restart();
        }
        self.dispatch_next_context(step)
    }

    fn dispatch_next_context(&mut self, step: &mut Step) -> Result<(), Fault> {
        if let Some(wave) = &mut self.context
            && let Some(request) = wave.request(self.steps)?
        {
            self.phase = Phase::Context;
            step.effects.push(Effect::ResolveContext {
                id: self.next_id()?,
                request,
            });
            return Ok(());
        }
        self.dispatch_program_context(step)
    }

    fn dispatch_program_context(&mut self, step: &mut Step) -> Result<(), Fault> {
        if self.programs.as_ref().is_some_and(|runtime| runtime.sections.is_some()) {
            return self.fixed_program_contexts(step);
        }
        if self.resolve_program_contexts {
            self.phase = Phase::ProgramContextCatalog;
            step.effects.push(Effect::CaptureModelCatalog {
                id: self.next_id()?,
                context_only: true,
                pair_if_empty: self.can_pair_catalog(),
                disable_choice: self.model_stage.request_change(true).disable_tools,
                dispatch: None,
            });
            return Ok(());
        }
        self.after_context(step)
    }

    fn after_context(&mut self, step: &mut Step) -> Result<(), Fault> {
        self.retire_programs(step)?;
        if self.session_operations {
            self.tallies.memory.record(Status::Success);
        }
        if !std::mem::take(&mut self.injected.late) {
            self.project_injected(step);
        }
        if self.maintain_pressure(step)? {
            return Ok(());
        }
        self.begin_work_step(step)
    }

    pub(super) fn accept_context(
        &mut self,
        step: &mut Step,
        (effect, reply): (super::EffectId, Reply),
    ) -> Result<(), Fault> {
        let trace = &self.config.trace_id;
        let wave = self.context.as_mut().ok_or(Fault::CompletionKind)?;
        if let Some(write) = wave.accept(reply, || {
            super::trace::message_id(b"agent-sdk context section\0", trace.as_bytes(), u64::from(effect.0))
        })? {
            self.commit_context(step, write);
        }
        self.dispatch_next_context(step)
    }

    fn commit_context(&mut self, step: &mut Step, write: Write) {
        let message = Arc::new(Message {
            role: "user".into(),
            content: vec![ContentBlock {
                kind: "text".into(),
                fields: ExtraFields::from_iter([("text".into(), Value::String(write.text))]),
            }],
            extra: ExtraFields::from_iter([
                ("id".into(), Value::String(write.id)),
                ("source".into(), json!({"kind": "app", "producer": write.producer})),
            ]),
        });
        if let Some(prior) = write.prior
            && let Some(position) = self
                .history
                .iter()
                .position(|item| item.extra.get("id").and_then(Value::as_str) == Some(prior.as_str()))
        {
            if let Some(slot) = self.history.get_mut(position) {
                *slot = message.clone();
            }
            step.replacements
                .push((step.history.len(), HistoryTarget::VisibleMessage(prior)));
        } else {
            self.history.push(message.clone());
        }
        step.history.push(HistoryEvent::User { message });
    }

    pub(super) fn context_touch(&mut self, tool: &super::ToolCall, failed: bool) {
        if let Some(context) = &mut self.context {
            context.touches.push(Touch {
                tool_name: tool.tool_name.clone(),
                raw_arguments: tool.raw_arguments.clone(),
                failed,
            });
        }
    }
}
