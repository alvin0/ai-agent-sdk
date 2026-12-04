//! Repetition guards for model-issued tool calls.

#[derive(Clone, Copy, Eq, PartialEq)]
enum Quote {
    Outside,
    Inside,
    Escaped,
}

impl Quote {
    fn advance(self, unit: u16) -> Self {
        match (self, unit) {
            (Self::Outside, 0x22) | (Self::Escaped, _) => Self::Inside,
            (Self::Inside, 0x5c) => Self::Escaped,
            (Self::Inside, 0x22) => Self::Outside,
            (state, _) => state,
        }
    }
}

/// Hash raw UTF-16 arguments while ignoring JSON whitespace outside quotes.
/// Unpaired surrogates are included as individual code units, just like paired ones.
#[must_use]
pub fn tool_argument_fingerprint(units: &[u16]) -> String {
    let mut first = 0x811c9dc5_u32;
    let mut second = 0x9e3779b9_u32;
    let mut length = 0_u64;
    let mut length_low = 0_u32;
    let mut quote = Quote::Outside;
    for &unit in units {
        if quote == Quote::Outside && matches!(unit, 0x20 | 0x09 | 0x0a | 0x0d) {
            continue;
        }
        length += 1;
        length_low = length_low.wrapping_add(1);
        first = (first ^ u32::from(unit)).wrapping_mul(0x01000193);
        second = (second ^ u32::from(unit).wrapping_add(length_low)).wrapping_mul(0x85ebca6b);
        quote = quote.advance(unit);
    }
    let mut fingerprint = String::with_capacity(29);
    append_base36(&mut fingerprint, length);
    fingerprint.push(':');
    append_base36(&mut fingerprint, u64::from(first));
    fingerprint.push(':');
    append_base36(&mut fingerprint, u64::from(second));
    fingerprint
}

fn append_base36(output: &mut String, mut value: u64) {
    let mut digits = ['0'; 13];
    let mut length = 0;
    for slot in &mut digits {
        let Some(digit) = u32::try_from(value % 36)
            .ok()
            .and_then(|digit| char::from_digit(digit, 36))
        else {
            break;
        };
        *slot = digit;
        length += 1;
        value /= 36;
        if value == 0 {
            break;
        }
    }
    output.extend(digits.into_iter().take(length).rev());
}

/// Project consecutive counts across a batch. The leading key refers to the
/// prior call, with its existing count. Following keys refer to model-order calls.
#[must_use]
pub fn project_tool_repeats(keys: &[u32], previous_count: f64) -> Vec<f64> {
    projected_counts(keys, previous_count).collect()
}

/// The first byte indicates whether any call meets the limit, followed by one
/// flag for each call in model order.
#[must_use]
pub fn plan_tool_repeat_limit(keys: &[u32], previous_count: f64, limit: f64) -> Vec<u8> {
    let mut plan = Vec::with_capacity(keys.len().max(1));
    plan.push(0);
    let mut any = 0;
    for count in projected_counts(keys, previous_count) {
        let reached = u8::from(count >= limit);
        any |= reached;
        plan.push(reached);
    }
    if let Some(aggregate) = plan.first_mut() {
        *aggregate = any;
    }
    plan
}

fn projected_counts(keys: &[u32], previous_count: f64) -> impl ExactSizeIterator<Item = f64> {
    let mut keys = keys.iter().copied();
    let mut preceding = keys.next().unwrap_or_default();
    let mut count = previous_count;
    keys.map(move |key| {
        count = if key == preceding { count + 1.0 } else { 1.0 };
        preceding = key;
        count
    })
}

/// The maximum-count cycle at the end of the evaluated sequence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ToolSuffixCycle {
    pub period: u32,
    pub repetitions: u32,
}

/// Compare an interned sequence of action identities in first-seen order.
/// The smallest period wins ties. A NaN or subunit limit permits no cycles.
#[must_use]
pub fn repeated_tool_suffix_cycle(steps: &[u32], max_period: f64) -> Option<ToolSuffixCycle> {
    if max_period.is_nan() {
        return None;
    }
    let mut best = None;
    let mut max_repetitions = 1;
    for period in 1..=steps.len() / 2 {
        let numeric_period = u32::try_from(period).ok()?;
        if f64::from(numeric_period) > max_period {
            break;
        }
        let mut chunks = steps.rchunks_exact(period);
        let tail = chunks.next()?;
        let repetitions = 1 + chunks.take_while(|candidate| *candidate == tail).count();
        if repetitions > max_repetitions {
            max_repetitions = repetitions;
            best = Some(ToolSuffixCycle {
                period: numeric_period,
                repetitions: u32::try_from(repetitions).ok()?,
            });
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::{
        ToolSuffixCycle, plan_tool_repeat_limit, project_tool_repeats, repeated_tool_suffix_cycle,
        tool_argument_fingerprint,
    };

    #[test]
    fn fingerprints_json_outside_quotes_and_preserves_surrogate_units() {
        let a: Vec<_> = r#"{ "q" : "a \" b" }"#.encode_utf16().collect();
        let b: Vec<_> = r#"{"q":"a \" b"}"#.encode_utf16().collect();
        assert_eq!(tool_argument_fingerprint(&a), tool_argument_fingerprint(&b));
        assert_eq!(tool_argument_fingerprint(&[0xd800]), "1:190qvz:57fp48");
        assert_eq!(tool_argument_fingerprint(&[0xfffd]), "1:x7gylk:6h3o31");
        assert_eq!(tool_argument_fingerprint(&[0xd83e, 0xddea]), "2:1s544gh:qmpi0q");
        assert_eq!(tool_argument_fingerprint(&[]), "0:ztntfp:17wdrqx");
    }

    #[test]
    fn projects_only_uninterrupted_repeated_calls() {
        assert_eq!(project_tool_repeats(&[4, 4, 4, 1, 4], 2.0), [3.0, 4.0, 1.0, 1.0]);
        assert_eq!(project_tool_repeats(&[0, 1, 2, 2], 0.0), [1.0, 1.0, 2.0]);
        assert!(project_tool_repeats(&[3], 2.0).is_empty());
    }

    #[test]
    fn plans_aggregate_and_individual_repeat_limits_in_call_order() {
        assert_eq!(plan_tool_repeat_limit(&[4, 4, 4, 1, 4], 2.0, 4.0), [1, 0, 1, 0, 0]);
        assert_eq!(plan_tool_repeat_limit(&[], 2.0, 0.0), [0]);
        assert_eq!(plan_tool_repeat_limit(&[4], 2.0, 0.0), [0]);
    }

    #[test]
    fn repeat_limits_use_ieee_comparison() {
        let keys = [4, 4, 1, 4];
        assert_eq!(
            plan_tool_repeat_limit(&keys, f64::INFINITY, f64::INFINITY),
            [1, 1, 0, 0]
        );
        assert_eq!(plan_tool_repeat_limit(&keys, f64::NAN, 1.0), [1, 0, 1, 1]);
        assert_eq!(plan_tool_repeat_limit(&keys, 2.0, f64::NAN), [0, 0, 0, 0]);
    }

    #[test]
    fn detects_suffix_cycles_with_incomplete_prefix_and_picks_more_repetitions() {
        let steps = [0, 1, 2, 1, 2, 1, 2];
        assert_eq!(
            repeated_tool_suffix_cycle(&steps, 4.0),
            Some(ToolSuffixCycle {
                period: 2,
                repetitions: 3
            })
        );
        assert_eq!(repeated_tool_suffix_cycle(&steps, 1.9), None);
        assert_eq!(repeated_tool_suffix_cycle(&[0, 0, 0, 0], f64::NAN), None);
        assert_eq!(
            repeated_tool_suffix_cycle(&[1, 1, 1, 1], f64::INFINITY),
            Some(ToolSuffixCycle {
                period: 1,
                repetitions: 4
            })
        );
    }
}
