use super::Active;
use crate::run_engine::{
    Event, Fault, HistoryEvent, ModelFailure, Reason, Step,
    history_log::{HistoryLog, ReservedInputs, Write},
    history_surface::{Operation, Replacement, Sequence},
    protocol::HistoryTarget,
    wire::WireFault,
};
use std::collections::BTreeMap;

/// Store what the step adds. Returns whether the history took it. A refusal ends the run.
pub(super) fn commit_history(log: &mut HistoryLog, active: &mut Active, step: &mut Step) -> Result<bool, WireFault> {
    if active.host_error.is_none() {
        active.host_error = step
            .host_failure
            .as_ref()
            .and_then(|failure| failure.diagnostic.clone());
    }
    let implied = std::mem::take(&mut active.run.told.implied);
    let entries = std::mem::take(&mut step.history);
    if entries.is_empty() {
        active.run.mark_reached();
        return Ok(true);
    }
    let latest = entries.iter().rev().find_map(|entry| match entry {
        HistoryEvent::Assistant { message, .. } => Some(message.clone()),
        _ => None,
    });
    let mut entries = entries;
    let queued = step.injected.clone();
    let last_input = queued.as_ref().is_some_and(|positions| positions.end == entries.len());
    let waiting = if last_input {
        let count = active.run.injected.count();
        entries.truncate(entries.len().saturating_sub(count));
        count
    } else {
        0
    };
    let reserved = queued.filter(|_| !last_input).map(|positions| ReservedInputs {
        positions,
        queue: &active.run.injected,
    });
    let recorded_successes = std::mem::take(&mut step.pending_tool_successes);
    let persisted = log.persisted_images();
    let added = check_errors(&entries, log.next_entry())
        .and_then(|()| append_history(log, entries, &step.replacements, reserved));
    let added = match added {
        Ok(added) => added,
        Err(fault) => {
            reject_tool_results(active, recorded_successes)?;
            active.run.withdraw_hooks(step, implied);
            return history_fault(log, active, step, fault);
        }
    };
    project_committed_images(added, active, step);
    if log.persisted_images() != persisted {
        log.prune_projection(&mut active.run.history).map_err(WireFault::Run)?;
    }
    active.committed_messages = active.run.history.len().saturating_sub(waiting);
    if let Some(message) = latest {
        active.latest_assistant = Some(message);
    }
    if last_input {
        if let Err(fault) = log.append_queued(&mut active.run.injected) {
            return history_fault(log, active, step, fault);
        }
        active.committed_messages = active.run.history.len();
    } else if step.injected.is_some() {
        active.run.injected.clear();
    }
    active.run.mark_reached();
    Ok(true)
}

/// A tool error without a text can come from a callback. No other part of a result does.
fn check_errors(entries: &[HistoryEvent], first: usize) -> Result<(), WireFault> {
    for (index, entry) in entries.iter().enumerate() {
        let HistoryEvent::ToolResult { result, .. } = entry else {
            continue;
        };
        if let Some(message) = &result.invalid {
            return Err(WireFault::Run(Fault::InvalidHistoryContent {
                message: format!("history entry {} {message}", first + index),
            }));
        }
        if let Some(error) = &result.error {
            error.check_text(first + index).map_err(WireFault::Run)?;
        }
    }
    Ok(())
}

fn reject_tool_results(active: &mut Active, count: u64) -> Result<(), WireFault> {
    let run = &mut active.run;
    run.tallies
        .tools
        .reject_uncommitted_successes(count)
        .map_err(WireFault::Run)?;
    // Each result refused by history also closes a failed tool operation.
    for _ in 0..count {
        run.ledger.fail(Some("TOOL_FAILED"));
    }
    Ok(())
}

fn project_committed_images(
    rows: &[crate::run_engine::history_log::Row<HistoryEvent>],
    active: &mut Active,
    step: &mut Step,
) {
    for row in rows {
        let HistoryEvent::Assistant {
            message,
            omitted_images: Some(_),
            ..
        } = &row.event
        else {
            continue;
        };
        replace_projected_images(&mut active.run.history, message);
        for effect in &mut step.effects {
            if let crate::run_engine::Effect::Model { messages, .. }
            | crate::run_engine::Effect::CheckpointModel { messages, .. } = effect
            {
                replace_projected_images(messages, message);
            }
        }
    }
}

fn replace_projected_images(
    history: &mut [std::sync::Arc<crate::model::Message>],
    projected: &std::sync::Arc<crate::model::Message>,
) {
    if let Some(id) = message_id(projected)
        && let Some(message) = history.iter_mut().rev().find(|message| message_id(message) == Some(id))
    {
        message.clone_from(projected);
    }
}

fn append_history<'history>(
    log: &'history mut HistoryLog,
    entries: Vec<HistoryEvent>,
    replacements: &[(usize, HistoryTarget)],
    reserved: Option<ReservedInputs<'_>>,
) -> Result<&'history [crate::run_engine::history_log::Row<HistoryEvent>], WireFault> {
    if replacements.is_empty() {
        let writes = entries
            .into_iter()
            .map(|event| Write {
                event,
                surface_op: Operation::default(),
            })
            .collect();
        return log.append_session_rows(writes, reserved);
    }
    let target_ids = index_visible_targets(log, &entries, replacements)?;
    let writes = entries
        .into_iter()
        .enumerate()
        .map(|(index, event)| {
            let replacement = replacements.iter().find(|(position, _)| *position == index);
            if let Some((_, HistoryTarget::VisiblePrompt(prior))) = replacement {
                let target = log
                    .surface()
                    .find(|entry| message_id(entry.message) == Some(prior.as_str()))
                    .ok_or(WireFault::Run(Fault::InvalidHistorySnapshot))?
                    .seq;
                return Ok(Write {
                    event,
                    surface_op: Operation::Replace(Replacement::single(target)),
                });
            }
            let targets = match replacement {
                Some((_, HistoryTarget::StepRow(prior))) if *prior < index => vec![log.pending_sequence(*prior)?],
                Some((_, HistoryTarget::StepRow(_))) => return Err(WireFault::Run(Fault::InvalidHistorySnapshot)),
                Some((_, HistoryTarget::VisibleMessage(prior))) => log
                    .surface()
                    .find(|entry| {
                        entry.message.extra.get("id").and_then(serde_json::Value::as_str) == Some(prior.as_str())
                    })
                    .map(|entry| entry.seq)
                    .into_iter()
                    .collect(),
                Some((_, HistoryTarget::VisibleSet(ids))) => prior_visible_targets(target_ids.as_ref(), ids, index)?,
                None | Some((_, HistoryTarget::VisiblePrompt(_))) => Vec::new(),
            };
            let replacement = (!targets.is_empty())
                .then(|| Replacement::explicit(targets))
                .transpose()
                .map_err(|_| WireFault::Run(Fault::InvalidHistorySnapshot))?;
            Ok(Write {
                event,
                surface_op: replacement.map_or_else(Operation::default, Operation::Replace),
            })
        })
        .collect::<Result<Vec<_>, WireFault>>()?;
    log.append_session_rows(writes, reserved)
}

fn index_visible_targets(
    log: &HistoryLog,
    entries: &[HistoryEvent],
    replacements: &[(usize, HistoryTarget)],
) -> Result<Option<VisibleTargets>, WireFault> {
    replacements
        .iter()
        .any(|(_, target)| matches!(target, HistoryTarget::VisibleSet(_)))
        .then(|| {
            let current = log
                .surface()
                .filter_map(|node| message_id(node.message).map(|id| (id.to_owned(), (node.seq, None))));
            let mut ids = current.collect::<BTreeMap<_, _>>();
            for (index, event) in entries.iter().enumerate() {
                if let Some(id) = event.message().and_then(|message| message_id(message)) {
                    ids.insert(id.to_owned(), (log.pending_sequence(index)?, Some(index)));
                }
            }
            Ok::<_, WireFault>(ids)
        })
        .transpose()
}

fn message_id(message: &crate::model::Message) -> Option<&str> {
    message.extra.get("id").and_then(serde_json::Value::as_str)
}

type VisibleTargets = BTreeMap<String, (Sequence, Option<usize>)>;

fn prior_visible_targets(
    known: Option<&VisibleTargets>,
    targets: &[String],
    index: usize,
) -> Result<Vec<Sequence>, WireFault> {
    let known = known.ok_or(WireFault::Run(Fault::InvalidHistorySnapshot))?;
    targets
        .iter()
        .map(|id| {
            known
                .get(id.as_str())
                .filter(|(_, pending)| pending.is_none_or(|position| position < index))
                .map(|(seq, _)| *seq)
                .ok_or(WireFault::Run(Fault::InvalidHistorySnapshot))
        })
        .collect()
}

pub(super) fn history_fault(
    log: &HistoryLog,
    active: &mut Active,
    step: &mut Step,
    error: WireFault,
) -> Result<bool, WireFault> {
    let reason = match error {
        WireFault::Run(Fault::HostFailure) => crate::run_engine::store_call::failure()?,
        WireFault::Run(fault) if fault.is_history_limit() => Reason::HistoryLimit {
            message: fault.to_string(),
        },
        WireFault::Run(Fault::InvalidHistoryContent { message }) => Reason::Error {
            failure: ModelFailure::refused_input(message),
        },
        error => return Err(error),
    };
    // The refused step can also have replaced messages. The next turn reads what the log keeps.
    active.run.history = log.messages().cloned().collect();
    active.committed_messages = active.run.history.len();
    // A call can stay open without its result.
    active.run.history_needs_pairing = true;
    step.injected = Some(0..0);
    active.run.recall_notice(step);
    if let Some(outcome) = &mut step.done {
        // The hooks know already why a recovered run failed.
        if !active.recovered {
            active.run.notify_terminal(&reason, None);
        }
        outcome.reason = reason;
    } else {
        active.run.finish(step, reason);
    }
    step.effects.clear();
    // The event of an entry follows it.
    let stored = |event: &Event| {
        matches!(
            event,
            Event::AssistantMessage { .. }
                | Event::AssistantReplacement { .. }
                | Event::ToolCall { .. }
                | Event::ToolResult { .. }
        )
    };
    let kept = step.events.iter().position(stored).unwrap_or(step.events.len());
    // The span of the model call still shows the reply that the history refused.
    if let Some(Event::AssistantMessage {
        message,
        by_model: true,
    }) = step.events.get(kept)
    {
        step.reply = Some(message.clone());
    }
    step.events.truncate(kept);
    step.closing_events = 0;
    step.maintenance.clear();
    Ok(false)
}

// Usage and the model's last text can share a packet with the reply.
// Only a journal access within that packet needs to advance the write.
impl super::JsonSession {
    pub fn reach_history(&mut self, event: &str) -> Result<(), WireFault> {
        use crate::run_engine::{Phase, listening::Moment};
        let Some(active) = &mut self.active else {
            return Ok(());
        };
        let Phase::Listening(Moment::Reply { journal, calls, .. }) = &mut active.run.phase else {
            return Ok(());
        };
        if event == "span-end" && calls.is_empty() {
            return Ok(());
        }
        let Some(HistoryEvent::Assistant { message, .. }) = journal.first() else {
            return Ok(());
        };
        let message = message.clone();
        let persisted = self.log.persisted_images();
        // A refused write is still owned by the normal failure path.
        let Ok(rows) = append_history(&mut self.log, journal.clone(), &[], None) else {
            return Ok(());
        };
        journal.clear();
        project_committed_images(rows, active, &mut Step::default());
        if self.log.persisted_images() != persisted {
            self.log
                .prune_projection(&mut active.run.history)
                .map_err(WireFault::Run)?;
        }
        active.latest_assistant = Some(message);
        active.committed_messages = active.run.history.len();
        Ok(())
    }
}
