//! Project guard decisions over the ordered calls in one tool batch.
use super::{Key, next_count};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
/// Repetition and failure thresholds. Defaults to warnings without stopping.
pub struct Limits {
    /// Warn after this many consecutive failures. Defaults to four.
    pub error_warning: u64,
    /// Warn after this many identical calls. Defaults to three.
    pub repeat_warning: u64,
    /// Warn after this many repetitions of an action sequence. Defaults to two.
    pub cycle_warning: u64,
    /// Longest sequence to test for cycles. Defaults to four actions.
    pub maximum_cycle_length: u64,
    /// Consecutive failures before requesting a final answer. Unbounded by default.
    pub errors: Option<u64>,
    /// Identical calls before requesting a final answer. Unbounded by default.
    pub repeats: Option<u64>,
    /// Repeated sequences before requesting a final answer. Unbounded by default.
    pub cycles: Option<u64>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            error_warning: 4,
            repeat_warning: 3,
            cycle_warning: 2,
            maximum_cycle_length: 4,
            errors: None,
            repeats: None,
            cycles: None,
        }
    }
}

impl Limits {
    pub(in crate::run_engine) fn valid(self) -> bool {
        [
            Some(self.error_warning),
            Some(self.repeat_warning),
            Some(self.cycle_warning),
            Some(self.maximum_cycle_length),
            self.errors,
            self.repeats,
            self.cycles,
        ]
        .into_iter()
        .flatten()
        .all(|limit| (1..=9_007_199_254_740_991).contains(&limit))
            && self.repeats.is_none_or(|limit| limit >= self.repeat_warning)
            && self.cycles.is_none_or(|limit| limit >= self.cycle_warning)
    }

    pub(super) fn project_repeats(self, prior: Option<(&Key, u32)>, keys: &[Key]) -> Vec<bool> {
        let Some(limit) = self.repeats else {
            return Vec::new();
        };
        let (mut previous, mut count) = prior.map_or((None, 0), |(key, count)| (Some(key), count));
        keys.iter()
            .map(|key| {
                count = next_count(previous, key, count);
                previous = Some(key);
                u64::from(count) >= limit
            })
            .collect()
    }

    pub(super) fn stops_cycle(self, count: u32) -> bool {
        self.cycles.is_some_and(|limit| u64::from(count) >= limit)
    }

    pub(super) fn stops_errors(self, count: u32) -> bool {
        self.errors.is_some_and(|limit| u64::from(count) >= limit)
    }
}

#[cfg(test)]
mod tests {
    use super::{Key, Limits};
    use crate::repetition::plan_tool_repeat_limit;

    #[test]
    fn projects_counts_in_the_same_order_as_the_preserved_policy() -> serde_json::Result<()> {
        let make_key = |id| Key::new(format!("tool{id}"), "{\"value\":1}");
        for limit in 1_u32..=8 {
            let config: Limits = serde_json::from_value(serde_json::json!({
                "repeatWarning": 1, "repeats": limit,
            }))?;
            assert!(config.valid());
            for seed in 0..32 {
                let ids: Vec<_> = (0..32).map(|index| (index / (seed % 7 + 1)) % 3).collect();
                let prior = make_key(0);
                let keys: Vec<_> = ids.iter().copied().map(make_key).collect();
                let previous = seed % 4;
                let planned = config.project_repeats(Some((&prior, previous)), &keys);
                let keys: Vec<_> = std::iter::once(0).chain(ids).collect();
                let expected = plan_tool_repeat_limit(&keys, f64::from(previous), f64::from(limit));
                assert_eq!(
                    planned,
                    expected.into_iter().skip(1).map(|flag| flag != 0).collect::<Vec<_>>()
                );
            }
        }
        Ok(())
    }

    #[test]
    fn validates_boundaries_and_warn_before_stop_constraints() -> serde_json::Result<()> {
        for text in [
            r#"{"errorWarning":0}"#,
            r#"{"repeats":9007199254740992}"#,
            r#"{"repeatWarning":7,"repeats":6}"#,
            r#"{"cycleWarning":3,"cycles":2}"#,
        ] {
            let limits: Limits = serde_json::from_str(text)?;
            assert!(!limits.valid());
        }
        let limits: Limits = serde_json::from_str(r#"{"errors":5,"cycles":6}"#)?;
        assert!(limits.valid());
        assert!(!limits.stops_errors(4));
        assert!(limits.stops_errors(5));
        assert!(!limits.stops_cycle(5));
        assert!(limits.stops_cycle(6));
        Ok(())
    }
}
