//! Inspect committed and pending history without materializing an external snapshot.
use crate::{
    agent_loop::terminal::{Evidence, Recovery},
    run_engine::{HistoryEvent, ModelFailure, Reason, catalog::ToolCatalog, protocol::Outcome, step_budget::Budget},
};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};

use super::HistoryLog;

pub(super) fn plan(
    (log, pending): (&HistoryLog, &[HistoryEvent]),
    tools: &ToolCatalog,
    outcome: &Outcome,
    (step_limit, admission_stop, queued): (bool, Option<Reason>, bool),
) -> Option<(Reason, Recovery)> {
    let rows = log.snapshot().after(0)?;
    let events = rows.iter().map(|row| &row.event).chain(pending);
    let prior = inspect(events.clone().rev(), rows.len().saturating_add(pending.len()));
    let answer = !crate::provider_http::policy::js_trim(&outcome.text).is_empty() || prior.image_answer;
    let reason = recover_reason(
        &outcome.reason,
        (answer, prior.unanswered || queued),
        (step_limit, admission_stop),
    )?;
    let evidence = evidence(events.skip(prior.start), tools);
    let recovery = Recovery::new(&label(&reason), &outcome.text, evidence);
    Some((reason, recovery))
}

struct Prior {
    image_answer: bool,
    unanswered: bool,
    start: usize,
}

fn inspect<'a>(events: impl Iterator<Item = &'a HistoryEvent>, total: usize) -> Prior {
    let mut image_answer = false;
    let mut found_assistant = false;
    let mut boundary = None;
    for (offset, event) in events.enumerate() {
        match event {
            HistoryEvent::User { message } if super::super::history_log::human_input(message) => {
                if boundary.is_none() {
                    boundary = Some((!found_assistant, total - offset));
                }
                if found_assistant {
                    break;
                }
            }
            HistoryEvent::Assistant {
                message,
                omitted_images,
                ..
            } if !found_assistant => {
                found_assistant = true;
                // The history leaves out the bytes of images that outgrow an entry.
                image_answer = omitted_images.is_some() || super::super::model_output::has_image(message);
                if boundary.is_some() {
                    break;
                }
            }
            _ => {}
        }
    }
    let (unanswered, start) = boundary.unwrap_or((false, 0));
    Prior {
        image_answer,
        unanswered,
        start,
    }
}

fn recover_reason(
    reason: &Reason,
    (answer, unanswered): (bool, bool),
    (step_limit, admission_stop): (bool, Option<Reason>),
) -> Option<Reason> {
    if matches!(reason, Reason::Aborted | Reason::EventBufferOverflow) {
        return None;
    }
    if let Reason::HistoryLimit { message } = reason {
        return Some(Reason::Error {
            failure: ModelFailure::local("TURN_RUNTIME_ERROR", message.clone()),
        });
    }
    let completed = matches!(reason, Reason::Completed);
    let answered = answer
        && (completed
            || matches!(
                reason,
                Reason::ConcludedByTool { .. }
                    | Reason::BudgetExhausted {
                        forced_final_answer: true,
                        ..
                    }
            ));
    if answered && (!unanswered || (completed && !step_limit && admission_stop.is_none())) {
        return None;
    }
    if answered {
        if let Some(reason) = admission_stop {
            return Some(reason);
        }
        if step_limit {
            return Some(Reason::BudgetExhausted {
                budget: Budget::Steps,
                forced_final_answer: false,
                trigger: None,
            });
        }
        return Some(Reason::Error {
            failure: ModelFailure::local("UNANSWERED_INPUT", "Accepted input remains unanswered.".into()),
        });
    }
    if completed {
        return Some(Reason::Error {
            failure: ModelFailure::local("EMPTY_FINAL_ANSWER", "The model ended without an answer.".into()),
        });
    }
    Some(reason.clone())
}

fn evidence<'a>(events: impl Iterator<Item = &'a HistoryEvent>, tools: &ToolCatalog) -> Vec<Evidence> {
    let mut calls = HashMap::new();
    let mut excerpts = VecDeque::with_capacity(8);
    for event in events {
        match event {
            HistoryEvent::ToolCall { call_id, name, .. } => {
                if !tools.get(name).is_some_and(|tool| tool.budget_exempt) {
                    calls.insert(call_id, name);
                }
            }
            HistoryEvent::ToolResult { call_id, result, .. } if !result.is_error => {
                if result
                    .meta
                    .as_ref()
                    .and_then(|meta| meta.get("declined"))
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    continue;
                }
                let Some(name) = calls.get(call_id) else { continue };
                let text = result
                    .content
                    .iter()
                    .filter(|block| block.kind == "text")
                    .filter_map(|block| block.fields.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n");
                let Some(excerpt) = Evidence::excerpt(name, &text) else {
                    continue;
                };
                if excerpts.len() == 8 {
                    excerpts.pop_front();
                }
                excerpts.push_back(excerpt);
            }
            _ => {}
        }
    }
    excerpts.into()
}

fn label(reason: &Reason) -> String {
    let budget = match reason {
        Reason::BudgetExhausted { budget, .. } => Some(budget.label()),
        _ => None,
    };
    crate::agent_loop::terminal::label(reason.name(), budget)
}

impl super::agent::Session {
    /// Prepare a recovery from the committed journal, with no model call or history append.
    /// Supply an empty string if no answer is available.
    pub fn terminal_recovery(&self, reason: &super::agent::EndReason, text: &str) -> Recovery {
        let budget = match reason {
            super::agent::EndReason::BudgetExhausted { budget, .. } => Some(budget.label()),
            _ => None,
        };
        let label = crate::agent_loop::terminal::label(reason.kind(), budget);
        let snapshot = self.state.log.snapshot();
        let entries = snapshot.after(0).unwrap_or_default();
        let events = entries.iter().map(|row| &row.event);
        let prior = inspect(events.clone().rev(), entries.len());
        let evidence = evidence(events.skip(prior.start), &self.state.tool_catalog);
        Recovery::new(&label, text, evidence)
    }
}
