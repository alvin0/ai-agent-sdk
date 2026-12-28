//! Bounded tool repetition state. Action patterns are admitted in model order.
mod limits;
mod recovery;
pub(in crate::run_engine) use recovery::is_reused;
mod used_calls;
use super::{Fault, SlotId, ToolCall, ToolId, ToolOutcome, ToolResult, step_budget::Budget};
use crate::{
    js_json_utf16,
    repetition::{ToolSuffixCycle, tool_argument_fingerprint},
};
pub(super) use limits::Limits;
use recovery::{Prior, Recovery};
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct Key {
    pub(super) tool: String,
    arguments: String,
}

impl Key {
    pub(super) fn new(tool: String, arguments: &str) -> Self {
        Self {
            tool,
            arguments: tool_argument_fingerprint(&js_json_utf16::units(arguments)),
        }
    }
}

pub(super) struct Guard {
    limits: Limits,
    errors: u32,
    recovery: Recovery,
    previous: Option<(Key, u32)>,
    cycle: CycleWindow<Vec<Key>>,
    hidden_calls: HashSet<String>,
}

pub(super) struct Warning {
    pub(super) producer: &'static str,
    pub(super) message: String,
}

impl Guard {
    pub(super) fn new(limits: Limits) -> Self {
        Self {
            limits,
            errors: 0,
            recovery: Recovery::default(),
            previous: None,
            cycle: CycleWindow::new(u32::try_from(limits.maximum_cycle_length).unwrap_or(u32::MAX)),
            hidden_calls: HashSet::new(),
        }
    }

    pub(super) fn record(&mut self, key: Key, failed: bool) -> Vec<Warning> {
        self.errors = if failed { self.errors.saturating_add(1) } else { 0 };
        let count = self
            .previous
            .as_ref()
            .map_or(1, |(prior, count)| next_count(Some(prior), &key, *count));
        let mut warnings = Vec::new();
        if warning(self.errors, self.limits.error_warning) {
            warnings.push(Warning {
                producer: "tool-loop-error-guard",
                message: format!(
                    concat!(
                        "The last {} tool calls failed. Read the errors, change the approach or the ",
                        "arguments, and do not retry the same failing call unchanged."
                    ),
                    self.errors,
                ),
            });
        }
        if warning(count, self.limits.repeat_warning) {
            warnings.push(Warning {
                producer: "tool-loop-repeat-guard",
                message: format!(
                    concat!(
                        "You have called {} with the same arguments {} consecutive times. ",
                        "Reassess before repeating it."
                    ),
                    key.tool, count,
                ),
            });
        }
        self.previous = Some((key, count));
        warnings
    }

    pub(super) fn round(&mut self, keys: Vec<Key>, limit: bool) -> Round {
        let repeated = if limit {
            self.limits
                .project_repeats(self.previous.as_ref().map(|(key, count)| (key, *count)), &keys)
        } else {
            Vec::new()
        };
        let prior = if repeated.iter().any(|&repeated| repeated) {
            self.recovery.retained()
        } else {
            None
        };
        let cycle = self.cycle.push(keys);
        Round {
            prior,
            cycle: limit && cycle.is_some_and(|value| self.limits.stops_cycle(value.repetitions)),
            warning: cycle.and_then(|cycle| self.cycle_warning(cycle)),
            repeated,
            ..Round::default()
        }
    }

    pub(super) fn remember(&mut self, call: &ToolCall, tool: Option<ToolId>, result: &ToolResult) {
        if self.limits.repeats.is_some() {
            self.recovery.record(call, tool, result);
        }
    }

    pub(super) fn reject(
        round: &mut Round,
        slot: SlotId,
        call: &ToolCall,
        (limited, tool): (bool, Option<ToolId>),
    ) -> Result<Option<ToolOutcome>, Fault> {
        let repeated = round.repeats(slot.index());
        if repeated
            && let Some(id) = tool
            && let Some(result) = Recovery::replay(round.prior.as_deref(), call, id)?
        {
            round
                .recovered
                .push(Key::new(call.tool_name.clone(), &call.raw_arguments));
            return Ok(Some(result));
        }
        round.denied_repeat |= repeated;
        let reason = round
            .refusal
            .or(repeated.then_some(Budget::RepeatedToolCall.label()))
            .filter(|_| limited);
        reason.map(declined).transpose()
    }

    pub(super) fn after(&mut self, round: Round, allow_idle_replan: bool) -> Option<Budget> {
        if round.cycle {
            return Some(Budget::ToolCallCycle);
        }
        if round.wall {
            return Some(Budget::ToolCalls);
        }
        if self.limits.stops_errors(self.errors) {
            return Some(Budget::ConsecutiveToolErrors);
        }
        if !round.repeated.iter().any(|&row| row) {
            return None;
        }
        let only_recovered = round.recovered.len() == round.repeated.len();
        let all_repeats_recovered = !round.denied_repeat && !round.recovered.is_empty();
        let can_replan = if only_recovered {
            allow_idle_replan && !round.failed
        } else {
            round.dispatched
        };
        let replanned = all_repeats_recovered
            && !round.declined
            && can_replan
            && self.recovery.first_replan(&round.recovered, only_recovered);
        (!replanned).then_some(Budget::RepeatedToolCall)
    }

    fn cycle_warning(&self, cycle: ToolSuffixCycle) -> Option<Warning> {
        if !warning(cycle.repetitions, self.limits.cycle_warning) {
            return None;
        }
        let message = format!(
            concat!(
                "Tool-use pattern repeated {} times across {} step(s). Reassess the approach ",
                "and identify concrete new evidence before continuing.",
            ),
            cycle.repetitions, cycle.period,
        );
        Some(Warning {
            producer: "tool-loop-cycle-guard",
            message,
        })
    }
}

#[derive(Default)]
pub(super) struct Round {
    pub(super) warning: Option<Warning>,
    cycle: bool,
    /// The batch asks for more calls than its tool budget has left.
    wall: bool,
    /// Why no call of this batch starts that counts against the budgets.
    refusal: Option<&'static str>,
    repeated: Vec<bool>,
    denied_repeat: bool,
    declined: bool,
    dispatched: bool,
    failed: bool,
    prior: Option<Arc<Prior>>,
    recovered: Vec<Key>,
}

impl Round {
    pub(super) fn repeats(&self, index: usize) -> bool {
        self.repeated.get(index).copied().unwrap_or(false)
    }

    /// A spent budget comes before a cycle, and a cycle before missing usage.
    pub(super) fn weigh(&mut self, spent: Option<Budget>, (wall, usage_required): (bool, bool)) {
        self.wall = wall;
        if usage_required || self.cycle || matches!(spent, Some(Budget::Tokens)) {
            self.prior = None;
        }
        self.refusal = spent
            .or(self.cycle.then_some(Budget::ToolCallCycle))
            .map(Budget::label)
            .or(usage_required.then_some("usage-required"));
    }

    pub(super) fn observe(&mut self, admitted: bool, declined: bool, failed: bool) {
        self.dispatched |= admitted;
        self.declined |= declined;
        self.failed |= failed;
    }
}

fn declined(reason: &str) -> Result<ToolOutcome, Fault> {
    let data = crate::agent_loop::schedule_policy::decline(&reason.into());
    let result: ToolResult = serde_json::from_value(data).map_err(|_| Fault::InvalidConfig)?;
    Ok(ToolOutcome {
        content: Some(result.content),
        meta: result.meta,
        budget_declined: true,
        ..ToolOutcome::default()
    })
}

fn next_count(prior: Option<&Key>, key: &Key, count: u32) -> u32 {
    if prior == Some(key) { count.saturating_add(1) } else { 1 }
}

fn warning(count: u32, interval: u64) -> bool {
    count != 0 && interval != 0 && u64::from(count).is_multiple_of(interval)
}

struct CycleWindow<A> {
    last: VecDeque<A>,
    streaks: Vec<(u32, u32)>,
    maximum: usize,
}

impl<A: Eq> CycleWindow<A> {
    fn new(max: u32) -> Self {
        let maximum = usize::try_from(max).unwrap_or(usize::MAX);
        Self {
            last: VecDeque::new(),
            streaks: Vec::new(),
            maximum,
        }
    }

    #[cfg(test)]
    fn project<Q: ?Sized + PartialEq<A>>(&self, action: &Q) -> Option<ToolSuffixCycle> {
        let counts = self
            .last
            .iter()
            .rev()
            .zip(&self.streaks)
            .map(|(old, (period, streak))| (*period, if action == old { streak.saturating_add(1) } else { 0 }));
        strongest(counts)
    }

    fn push(&mut self, action: A) -> Option<ToolSuffixCycle> {
        for (old, (_, streak)) in self.last.iter().rev().zip(&mut self.streaks) {
            *streak = if old == &action { streak.saturating_add(1) } else { 0 };
        }
        if self.last.len() >= self.maximum {
            self.last.pop_front();
        }
        if self.maximum != 0 {
            self.last.push_back(action);
            if self.streaks.len() < self.last.len()
                && let Ok(period) = u32::try_from(self.last.len())
            {
                self.streaks.push((period, 0));
            }
        }
        strongest(self.streaks.iter().copied())
    }
}

fn strongest(counts: impl Iterator<Item = (u32, u32)>) -> Option<ToolSuffixCycle> {
    let mut selected: Option<ToolSuffixCycle> = None;
    for (period, count) in counts {
        let repetitions = (count / period).saturating_add(1);
        if repetitions > 1 && selected.is_none_or(|cycle| repetitions > cycle.repetitions) {
            selected = Some(ToolSuffixCycle { period, repetitions });
        }
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::CycleWindow;
    use crate::repetition::repeated_tool_suffix_cycle;

    #[test]
    fn bounded_window_matches_complete_suffix_replay() {
        for seed in 0..64 {
            let mut history = Vec::new();
            let mut cycle = CycleWindow::new(4);
            for step in 0..128 {
                let action = (step * (seed / 8 + 1) / (seed % 8 + 1)) % 6;
                history.push(action);
                let expected = repeated_tool_suffix_cycle(&history, 4.0);
                assert_eq!(cycle.project(&action), expected);
                assert_eq!(cycle.push(action), expected);
            }
        }
    }
}
