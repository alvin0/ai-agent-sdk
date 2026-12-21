//! Decisions over captured request and response facts.

use std::collections::HashSet;

use super::result;

pub fn space_matches(actual: &[u16], expected: &[u16]) -> bool {
    actual == expected
}

pub fn valid_purpose(purpose: &str) -> bool {
    super::defaults::PURPOSES.contains(&purpose)
}

// Each host captures values in its own iterator order and transports numbers without coercion.
pub fn valid_vector_indexes(expected: &[f64], actual: &[f64]) -> bool {
    let mut allowed: HashSet<_> = expected.iter().filter_map(|&index| index_key(index)).collect();
    actual
        .iter()
        .all(|&index| index_key(index).is_some_and(|key| allowed.remove(&key)))
}

fn index_key(index: f64) -> Option<u64> {
    result::embedding_vector_number_matches(index, None).then(|| if index == 0.0 { 0 } else { index.to_bits() })
}

pub fn first_invalid_value(values: &[f64]) -> Option<u32> {
    values
        .iter()
        .position(|value| !value.is_finite())
        .and_then(|position| u32::try_from(position).ok())
}

pub fn matching_positions(values: &[f64], value: f64) -> Vec<u32> {
    values
        .iter()
        .enumerate()
        .filter(|&(_, &fact)| fact == value)
        .filter_map(|(position, _)| u32::try_from(position).ok())
        .collect()
}

pub fn first_width_mismatch(widths: &[f64], expected: f64) -> Option<u32> {
    widths
        .iter()
        .position(|&width| width != expected)
        .and_then(|position| u32::try_from(position).ok())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct InputFault {
    code: &'static str,
    message: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    item_indexes: Option<[usize; 1]>,
}

pub fn input_fault(shape: &[u8]) -> serde_json::Result<String> {
    match shape {
        [0] => input_issue(0, None),
        [1, items @ ..] => {
            let Some((index, &tag)) = items.iter().enumerate().find(|(_, tag)| !matches!(tag, 1 | 2)) else {
                return Ok(String::new());
            };
            input_issue(tag, Some(index))
        }
        _ => input_issue(u8::MAX, None),
    }
}

pub(crate) fn input_issue(tag: u8, index: Option<usize>) -> serde_json::Result<String> {
    let message = match tag {
        0 if index.is_none() => "embedding input values must be an array",
        3 => "embedding input must be a string or an array of content parts",
        4 => "embedding content parts must have type \"text\" and a string text value",
        _ => "invalid embedding input shape packet",
    };
    let item_indexes = index.map(|i| [i]);
    serde_json::to_string(&InputFault {
        code: super::errors::REQUEST_INVALID,
        message,
        item_indexes,
    })
}

#[cfg(test)]
mod tests {
    use super::{first_invalid_value, first_width_mismatch, input_fault, matching_positions, valid_vector_indexes};

    #[test]
    fn first_bad_input_shape_allocates_one_fault_at_its_original_index() -> serde_json::Result<()> {
        assert!(input_fault(&[1, 1, 2])?.is_empty());
        for index in 0..32 {
            let mut packet = vec![1; index + 1];
            packet.extend([4, 3]);
            let fault: serde_json::Value = serde_json::from_str(&input_fault(&packet)?)?;
            assert_eq!(fault.get("itemIndexes"), Some(&serde_json::json!([index])));
            assert_eq!(
                fault.get("code").and_then(serde_json::Value::as_str),
                Some(super::super::errors::REQUEST_INVALID)
            );
            assert!(
                fault
                    .get("message")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|message| message.contains("content parts"))
            );
        }
        Ok(())
    }

    #[test]
    fn validates_indexes_and_numeric_values_without_narrowing() {
        assert!(valid_vector_indexes(&[f64::MAX, 0.0], &[-0.0, f64::MAX]));
        assert!(!valid_vector_indexes(&[0.0, 1.0], &[0.0, -0.0]));
        assert!(!valid_vector_indexes(&[0.0, 1.0], &[0.0, 1.5]));
        assert_eq!(first_invalid_value(&[-0.0, f64::MAX, f64::NAN, f64::INFINITY]), Some(2));
        assert_eq!(first_width_mismatch(&[3.0, 2.0, 4.0], 3.0), Some(1));
        assert_eq!(matching_positions(&[0.0, 1.0, -0.0, f64::NAN], 0.0), [0, 2]);
    }
}
