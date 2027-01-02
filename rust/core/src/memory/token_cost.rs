use std::fmt;

pub(crate) const MESSAGE_FRAME: f64 = 4.0;
pub(crate) const RESULT_FRAME: f64 = 8.0;

pub(crate) fn total(system_length: f64, messages: f64, tools: f64) -> f64 {
    text_tokens(system_length) + messages + tools + 8.0
}

pub(crate) fn add_schema(total: f64, length: f64) -> f64 {
    total + text_tokens(length) + 8.0
}

// The estimator propagates an unknown image size as NaN. Keep an explicit
// operand for that case, distinct from the default for an omitted detail.
pub(crate) fn image_detail(detail: Option<&str>, omitted: bool) -> f64 {
    match detail {
        Some("low") => 0.0,
        Some("auto" | "high") => 1.0,
        Some("original") => 2.0,
        _ if omitted => 1.0,
        _ => -1.0,
    }
}

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
const TOKENS_PER_DOCUMENT_PAGE: f64 = 3_000.0;
const ASSUMED_DOCUMENT_PAGES: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidTokenProgram;

impl fmt::Display for InvalidTokenProgram {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid context token cost program")
    }
}

impl std::error::Error for InvalidTokenProgram {}

/// Estimate one context and its message costs from UTF-16 lengths and sizing facts.
///
/// The header is `[system_length, message_count, schema_count]`. For each message,
/// tags 1 and 2 open a tool-result group and terminate the current group, respectively.
/// Leaf tags 3 through 9 are text, reasoning, image detail, document pages, tool call,
/// native tool call, and other content. Text, image, document and serialized blocks
/// each consume one operand. Reasoning and tool calls consume two lengths.
/// The message groups are followed by the schema lengths.
pub fn estimate_context_cost(program: &[f64]) -> Result<Vec<f64>, InvalidTokenProgram> {
    estimate_context_cost_words(program.iter().copied())
}

/// Estimate a context by decoding its words as they are consumed.
pub fn estimate_context_cost_words(mut words: impl Iterator<Item = f64>) -> Result<Vec<f64>, InvalidTokenProgram> {
    let system = next(&mut words)?;
    let mut messages = count(&mut words)?;
    let mut schemas = count(&mut words)?;
    let mut message_total = 0.0;
    let mut schema_total = 0.0;
    let mut costs = vec![0.0];
    let mut groups = Vec::new();
    while messages > 0.0 {
        let cost = MESSAGE_FRAME + group_cost(&mut words, &mut groups)?;
        costs.push(cost);
        message_total += cost;
        messages -= 1.0;
    }
    while schemas > 0.0 {
        schema_total = add_schema(schema_total, next(&mut words)?);
        schemas -= 1.0;
    }
    if words.next().is_some() {
        return Err(InvalidTokenProgram);
    }
    *costs.first_mut().ok_or(InvalidTokenProgram)? = total(system, message_total, schema_total);
    Ok(costs)
}

fn group_cost(words: &mut impl Iterator<Item = f64>, stack: &mut Vec<f64>) -> Result<f64, InvalidTokenProgram> {
    let mut result = 0.0;
    loop {
        let tag = next(words)?;
        match tag {
            1.0 => {
                stack.push(result);
                result = RESULT_FRAME;
            }
            2.0 => {
                if let Some(parent) = stack.pop() {
                    result += parent;
                } else {
                    return Ok(result);
                }
            }
            _ => result += leaf_cost(tag, words)?,
        }
    }
}

fn leaf_cost(tag: f64, words: &mut impl Iterator<Item = f64>) -> Result<f64, InvalidTokenProgram> {
    let first = next(words)?;
    Ok(match tag {
        3.0 => text_tokens(first) + 2.0,
        4.0 => text_tokens(first) + text_tokens(next(words)?) + 2.0,
        5.0 => image_tokens(first),
        6.0 => document_tokens(first),
        7.0 => text_tokens(first) + text_tokens(next(words)?) + 8.0,
        8.0 => text_tokens(first) + 8.0,
        9.0 => text_tokens(first) + 4.0,
        10.0 => first,
        _ => return Err(InvalidTokenProgram),
    })
}

fn text_tokens(length: f64) -> f64 {
    (length / 4.0).ceil()
}

fn image_tokens(detail: f64) -> f64 {
    let patch_budget: f64 = match detail {
        0.0 => 256.0,
        1.0 => 2_500.0,
        2.0 => 10_000.0,
        _ => return f64::NAN,
    };
    (patch_budget * 1.2).ceil()
}

fn document_tokens(pages: f64) -> f64 {
    let pages = if pages > 0.0 && pages <= MAX_SAFE_INTEGER && pages.fract() == 0.0 {
        pages
    } else {
        ASSUMED_DOCUMENT_PAGES
    };
    pages * TOKENS_PER_DOCUMENT_PAGE
}

fn next(words: &mut impl Iterator<Item = f64>) -> Result<f64, InvalidTokenProgram> {
    words.next().ok_or(InvalidTokenProgram)
}

fn count(words: &mut impl Iterator<Item = f64>) -> Result<f64, InvalidTokenProgram> {
    let count = next(words)?;
    if (0.0..=MAX_SAFE_INTEGER).contains(&count) && count.fract() == 0.0 {
        Ok(count)
    } else {
        Err(InvalidTokenProgram)
    }
}

#[cfg(test)]
mod tests {
    use super::{InvalidTokenProgram, estimate_context_cost};

    #[test]
    fn estimates_nested_tool_results_and_unknown_pages() {
        let words = [
            5.0,
            2.0,
            1.0, // Header.
            1.0,
            3.0,
            5.0,
            1.0,
            5.0,
            0.0,
            2.0,
            2.0,
            2.0, // Nested tool results and an image.
            6.0,
            f64::NAN,
            2.0, // Document page count fallback.
            4.0, // Schema length.
        ];
        assert_eq!(estimate_context_cost(&words), Ok(vec![24_355.0, 332.0, 24_004.0]));
        assert_eq!(
            estimate_context_cost(&[0.0, 1.0, 0.0, 3.0, 4.0, 2.0]),
            Ok(vec![15.0, 7.0])
        );
    }

    #[test]
    fn rejects_incomplete_context_programs() {
        assert_eq!(
            estimate_context_cost(&[0.0, 1.0, 0.0, 1.0, 2.0]),
            Err(InvalidTokenProgram)
        );
        assert_eq!(estimate_context_cost(&[0.0, 0.0, 0.0, 2.0]), Err(InvalidTokenProgram));
    }
}
