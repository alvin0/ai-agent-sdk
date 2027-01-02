//! Choose and validate the model phase using facts the run already owns.
use super::{AgentRun, Fault, HistoryEvent, ModelFailure, Step};
use crate::model::{ContentBlock, ExtraFields};
use serde::Serialize;
use serde_json::{json, value::RawValue};

const FINAL_REQUEST: &str = concat!(
    "The process phase is complete. Return the final answer now in the requested output format. ",
    "Do not call tools.",
);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelStage {
    #[default]
    Standard,
    Process,
    Final,
    ForcedFinal,
}

impl ModelStage {
    /// A parser must produce a synchronous, lossless value before it can be published.
    pub(crate) fn parser_result<T>(checked: Option<T>) -> Result<T, &'static str> {
        checked.ok_or("structured output parser must return lossless JSON synchronously")
    }

    pub(super) const fn new(structured: bool, callable_tools: bool) -> Self {
        if !structured {
            Self::Standard
        } else if callable_tools {
            Self::Process
        } else {
            Self::Final
        }
    }

    pub(super) const fn is_standard(&self) -> bool {
        matches!(self, Self::Standard)
    }

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Process => "process",
            Self::Final => "final",
            Self::ForcedFinal => "forced-final",
        }
    }

    pub(super) fn validates(self, finish: &str) -> bool {
        self == Self::Final && finish == "stop"
    }

    pub(super) fn valid_json(text: &str) -> bool {
        serde_json::from_str::<&RawValue>(&crate::js_json_utf16::encode(text)).is_ok()
    }

    pub(super) fn failure(self, has_tool_calls: bool, valid: bool) -> Option<ModelFailure> {
        if !matches!(self, Self::Final | Self::ForcedFinal) {
            return None;
        }
        if has_tool_calls {
            return Some(ModelFailure::local(
                ModelFailure::DISABLED_CALL,
                "model emitted a host tool call during the final output phase".into(),
            ));
        }
        (!valid).then(|| {
            ModelFailure::local(
                "MALFORMED_RESPONSE",
                "model returned invalid JSON or failed the structured output validator".into(),
            )
        })
    }
}

impl AgentRun {
    /// A run with a structured answer works in one stage and answers in another.
    /// More work can follow an answer, and then the work stage is back.
    pub(super) fn start_stage(&mut self, callable_tools: bool) {
        self.work_stage = ModelStage::new(true, callable_tools);
        self.model_stage = self.work_stage;
    }

    pub(super) fn finish_structured_process(&mut self, step: &mut Step) -> Result<(), Fault> {
        self.model_stage = ModelStage::Final;
        self.budget.retried_empty = false;
        // A reminder asks the model to use its tools well. This request has none.
        self.pending_token_reminder = None;
        let message = self.message(
            "user",
            vec![ContentBlock {
                kind: "text".into(),
                fields: ExtraFields::from_iter([("text".into(), json!(FINAL_REQUEST))]),
            }],
            json!({"kind":"app","producer":"structured-output-finalizer"}),
        );
        step.history.push(HistoryEvent::User {
            message: message.clone(),
        });
        self.history.push(message);
        self.next_request(step, true)
    }
}
