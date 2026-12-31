//! Configuration policies for the high-level agent modes.

use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

pub mod catalog;
pub(crate) mod completion_schema;
pub(crate) mod control_text;
pub mod draft;
mod progress;
pub mod setup;
pub(crate) mod submission;
pub mod user_input;

pub use progress::{ProgressEvent, SUBMISSION, advance as advance_progress, progress};
pub use submission::validate as validate_submission;
pub use user_input::parse as parse_user_input;

const BASIC_INSTRUCTIONS: &str = concat!(
    "Work as a bounded tool-using agent. Use available tools proactively when they materially improve correctness. ",
    "Stay within the configured iteration budget, then give the best final answer supported by the gathered results.",
);

const DEEP_INSTRUCTIONS: &str = concat!(
    "Work autonomously in deep mode. After every tool result, compare the evidence against the user objective ",
    "and all constraints; continue until gaps are closed. ",
    "Do not treat a plausible draft as completion. When the work is actually complete, call submit_result ",
    "with a summary and concrete evidence, then provide the final answer. ",
    "Put verification summaries and evidence in the self-check tool call. Deliver the current user or ",
    "assigned task's requested answer or artifact in its requested format, including exact text or JSON. ",
    "Add verification commentary only when that format permits it.",
);

const ASK: &str = concat!(
    "If a missing fact or material user choice blocks correct progress, call ",
    "request_user_input and continue after the answer.",
);
const NO_ASK: &str = "If blocked by missing user input, state that limitation plainly in the final response.";
const HUMAN_IN_LOOP: &str = concat!(
    " For material choices, surface 2-3 concise options with the recommended option first; ",
    "the UI also permits free-form feedback.",
);
const COMMENTARY: &str = concat!(
    "Never reveal private chain-of-thought. Use concise user-visible commentary for intent, progress, ",
    "observations, and decisions.",
);

pub fn instructions(mode: &str, can_ask_user: bool) -> String {
    if mode == "basic" {
        return BASIC_INSTRUCTIONS.into();
    }
    let ask = if can_ask_user { ASK } else { NO_ASK };
    let hil = if mode == "deep-human-in-loop" {
        HUMAN_IN_LOOP
    } else {
        ""
    };
    format!("{DEEP_INSTRUCTIONS} {ask}{hil} {COMMENTARY}")
}

pub fn policy(operation: &str, input: &Value) -> Result<Value, Fault> {
    match operation {
        "modeControlText" => Ok(json!(match input.as_str() {
            Some("accept") => control_text::ACCEPT,
            Some("acceptWithDraft") => control_text::ACCEPT_DRAFT,
            Some("orphan") => control_text::ORPHAN,
            Some("checkInput") => control_text::CHECK_INPUT,
            Some("checkTool") => control_text::CHECK_TOOL,
            _ => control_text::CHECK,
        })),
        "modeUserInputSchema" => serde_json::from_str(include_str!("user_input_schema.json"))
            .map_err(|error| Fault::new("TypeError", error.to_string())),
        "modeInstructions" => Ok(json!(instructions(
            input.get("mode").and_then(Value::as_str).unwrap_or_default(),
            input.get("canAskUser").and_then(Value::as_bool).unwrap_or_default(),
        ))),
        "modeValid" => Ok(json!(matches!(
            input.as_str(),
            Some("basic" | "deep" | "deep-human-in-loop")
        ))),
        "modeMaxTurnsValid" => Ok(json!(
            input == "auto"
                || input
                    .as_u64()
                    .is_some_and(|count| (1..=9_007_199_254_740_991).contains(&count))
        )),
        _ => Err(Fault::new("TypeError", "Unknown Core agent mode policy operation")),
    }
}

pub fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "modeCatalogRegister" | "modeCatalogOrder" => catalog::dispatch(operation, input, host),
        "modeTurnSetup" => setup::setup(input, host),
        "modeFinalizePrompt" => setup::finalize(host),
        "modeSubmission" => validate_submission(input, host),
        "modeParseUserInput" => parse_user_input(host),
        "modeProgress" => progress(input, host),
        "modeReconcileDraft" => draft::reconcile(host),
        "modeFallbackDraft" => draft::fallback(host),
        "modeInvalidateDraft" => draft::invalidate(host),
        _ => policy(operation, input),
    }
}
