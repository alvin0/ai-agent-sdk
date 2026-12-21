//! Deep-mode decisions use a retained self-check and the current tool batch.
use crate::{
    agent_mode::{DeepModeDecision, Fact, deep_mode_decision},
    provider_http::policy::js_trim,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::convert::Infallible;
mod answer;
pub(in crate::run_engine) mod clarification;
mod finalization;
pub(in crate::run_engine) mod marker;
pub(super) mod question;
mod run;
pub(super) use run::{Run, changes_objective};

pub(super) const SUBMIT: &str = crate::agent_mode::control_names::COMPLETE;
/// An immutable model-facing schema for the typed self-check operation.
pub fn tool_schema() -> Result<String, super::WireFault> {
    #[derive(Serialize)]
    struct Schema<'a> {
        name: &'static str,
        description: &'static str,
        parameters: &'a serde_json::value::RawValue,
    }

    let parameters =
        serde_json::from_str(crate::mode::completion_schema::PARAMETERS).map_err(super::WireFault::Input)?;
    super::wire::encode(&Schema {
        name: SUBMIT,
        description: crate::mode::completion_schema::DESCRIPTION,
        parameters,
    })
}

const LIMIT: u32 = crate::agent_mode::answer_limit::UNVERIFIED_ANSWER_LIMIT;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Mode {
    #[default]
    Basic,
    Deep,
    DeepHumanInLoop,
}

impl Mode {
    pub(in crate::run_engine) const fn name(self) -> &'static str {
        match self {
            Self::Basic => "basic",
            Self::Deep => "deep",
            Self::DeepHumanInLoop => "deep-human-in-loop",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Generation(pub(super) u32);

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Submission {
    summary: String,
    evidence: Vec<String>,
}

impl Submission {
    pub(super) fn parse(value: Value) -> Result<Self, &'static str> {
        let fields = value.as_object().ok_or("submit_result arguments must be an object")?;
        let summary = fields
            .get("summary")
            .and_then(Value::as_str)
            .filter(|s| !js_trim(s).is_empty())
            .ok_or("summary must be a non-empty string")?;
        let evidence = fields
            .get("evidence")
            .and_then(Value::as_array)
            .and_then(|items| {
                items
                    .iter()
                    .map(|value| {
                        value
                            .as_str()
                            .filter(|text| !js_trim(text).is_empty())
                            .map(str::to_owned)
                    })
                    .collect()
            })
            .ok_or("evidence must be an array of non-empty strings")?;
        Ok(Self {
            summary: summary.to_owned(),
            evidence,
        })
    }
}

struct Held<T> {
    generation: Generation,
    value: T,
}

#[derive(Clone, Copy)]
pub(super) struct Call<'a> {
    pub(super) name: &'a str,
    pub(super) completion_exempt: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Invalidated {
    Tool,
    Input,
}

#[derive(PartialEq, Eq)]
pub(super) enum Prompt {
    HaveDraft,
    NoDraft,
    Orphan,
}

#[derive(Default)]
pub(super) struct Deep {
    completion: Option<Held<Submission>>,
    candidate: Option<Held<Submission>>,
    draft: Option<Held<String>>,
    invalidated: Option<Invalidated>,
    unverified: u32,
    orphan_nudged: bool,
}

impl Deep {
    #[cfg(test)]
    pub(super) fn submission(
        &mut self,
        input: Value,
        calls: &[Call<'_>],
        generation: Generation,
    ) -> Result<Value, &'static str> {
        self.admitted_submission(input, isolated_submission(calls.iter().copied()), generation)
    }

    fn admitted_submission(
        &mut self,
        input: Value,
        eligible: bool,
        generation: Generation,
    ) -> Result<Value, &'static str> {
        let submission = Submission::parse(input)?;
        if !eligible {
            return Ok(json!({
                "accepted": false,
                "instruction": concat!(
                    "Review the tool results, then call submit_result exactly once without substantive ",
                    "sibling tools. This batch has no accepted self-check.",
                ),
            }));
        }
        let instruction = super::deep_prompts::accepted(self.draft.is_some());
        let result = json!({
            "accepted": true, "summary": submission.summary,
            "evidence": submission.evidence, "instruction": instruction,
        });
        self.candidate = Some(Held {
            generation,
            value: submission,
        });
        Ok(result)
    }

    fn answered_clarification(&mut self) {
        self.draft = None;
        self.candidate = None;
        self.completion = None;
    }

    fn keep_draft(&mut self, text: String, generation: Generation) {
        self.draft = Some(Held {
            value: text,
            generation,
        });
    }

    pub(super) fn begin_step(&mut self) {
        self.candidate = None;
    }

    pub(super) fn tool_completed(&mut self, call: Call<'_>, dispatched: bool) {
        if dispatched && call.name != SUBMIT && !call.completion_exempt {
            if self.completion.take().is_some() {
                self.invalidated = Some(Invalidated::Tool);
            }
            self.unverified = 0;
        }
    }

    pub(super) fn finish_step(&mut self, permitted: bool, generation: Generation) {
        if let Some(candidate) = self.candidate.take().filter(|_| permitted) {
            if candidate.generation != generation {
                self.invalidated = Some(Invalidated::Input);
            } else {
                self.completion = Some(candidate);
                self.invalidated = None;
            }
        }
    }

    pub(super) fn steering(&mut self, generation: Generation) {
        if self
            .completion
            .as_ref()
            .is_some_and(|held| held.generation < generation)
        {
            self.completion = None;
            self.invalidated = Some(Invalidated::Input);
        }
        if self.candidate.as_ref().is_some_and(|held| held.generation < generation) {
            self.candidate = None;
            self.invalidated = Some(Invalidated::Input);
        }
        if self.draft.as_ref().is_some_and(|held| held.generation < generation) {
            self.draft = None;
        }
    }

    pub(super) fn completion(&self) -> Option<&Submission> {
        self.completion.as_ref().map(|held| &held.value)
    }

    pub(super) fn retained_draft(&self) -> Option<&str> {
        self.draft.as_ref().map(|held| held.value.as_str())
    }

    pub(super) fn resolve_marker(&self, text: &str) -> String {
        let marker = crate::agent_mode::control_names::UNCHANGED_ANSWER_MARKER;
        if js_trim(text) == marker {
            return self
                .draft
                .as_ref()
                .filter(|_| self.completion.is_some())
                .map_or_else(String::new, |held| held.value.clone());
        }
        if text.contains(marker) {
            js_trim(&text.replace(marker, "")).to_owned()
        } else {
            text.to_owned()
        }
    }

    pub(super) fn next(&mut self, text: &str, generation: Generation, facts: StopFacts) -> Option<Prompt> {
        let read = |fact| Ok::<_, Infallible>(self.fact(fact, text, &facts));
        match deep_mode_decision(read, f64::from(LIMIT)).unwrap_or_else(|never| match never {}) {
            DeepModeDecision::Ignore | DeepModeDecision::HonorHook => None,
            DeepModeDecision::NudgeOrphan => {
                self.orphan_nudged = true;
                Some(Prompt::Orphan)
            }
            DeepModeDecision::PromptWithDraft => {
                self.draft = Some(Held {
                    generation,
                    value: text.to_owned(),
                });
                Some(Prompt::HaveDraft)
            }
            DeepModeDecision::PromptWithoutDraft => Some(Prompt::NoDraft),
        }
    }

    fn fact(&mut self, fact: Fact, text: &str, facts: &StopFacts) -> f64 {
        let on = match fact {
            Fact::YieldOverride => facts.yielded,
            Fact::ContinueWithContext => facts.continued,
            Fact::Completed => facts.completed,
            Fact::CanContinue => facts.can_continue,
            Fact::HasCompletion => self.completion.is_some(),
            Fact::HasDraft => self.draft.is_some(),
            Fact::AlreadyNudged => self.orphan_nudged,
            Fact::MarkerReply => facts.marker_reply,
            Fact::MarkerText => {
                facts.marker_reply || js_trim(text) == crate::agent_mode::control_names::UNCHANGED_ANSWER_MARKER
            }
            Fact::HasText => !js_trim(text).is_empty(),
            Fact::UserAborted => false,
            Fact::IncrementAnswers => {
                self.unverified = self.unverified.saturating_add(1);
                return f64::from(self.unverified);
            }
            _ => false,
        };
        f64::from(u8::from(on))
    }

    pub(super) fn prompt(&self, kind: Prompt) -> &'static str {
        use super::deep_prompts;
        if matches!(kind, Prompt::Orphan) {
            return deep_prompts::orphan();
        }
        match self.invalidated {
            Some(Invalidated::Input) => deep_prompts::check_after_input(),
            Some(Invalidated::Tool) => deep_prompts::check_after_tool(),
            None => deep_prompts::check(),
        }
    }
}

fn isolated_submission<'a>(calls: impl IntoIterator<Item = Call<'a>>) -> bool {
    let mut submitted = false;
    let isolated = calls.into_iter().all(|call| {
        if call.name == SUBMIT {
            !std::mem::replace(&mut submitted, true)
        } else {
            call.completion_exempt
        }
    });
    isolated && submitted
}

pub(super) struct StopFacts {
    pub(super) yielded: bool,
    pub(super) continued: bool,
    pub(super) completed: bool,
    pub(super) can_continue: bool,
    pub(super) marker_reply: bool,
}

#[cfg(test)]
mod tests;
