use crate::js_text::is_js_whitespace;
use std::iter;
use std::ops::Range;

mod stream;
pub use stream::ObservationRedactionScanner;

const BEARER: &[u8] = b"bearer";
const CREDENTIAL_NAMES: [(&[u8], &[u8]); 9] = [
    (b"authorization", b""),
    (b"proxy", b"authorization"),
    (b"api", b"key"),
    (b"access", b"token"),
    (b"refresh", b"token"),
    (b"id", b"token"),
    (b"client", b"secret"),
    (b"password", b""),
    (b"session", b"secret"),
];
const REDACTED: &str = "[REDACTED]";
const SPACE: u16 = b' ' as u16;
const EQUALS: u16 = b'=' as u16;
const COLON: u16 = b':' as u16;
const DASH: u16 = b'-' as u16;
const UNDERSCORE: u16 = b'_' as u16;
const COMMA: u16 = b',' as u16;
const SEMICOLON: u16 = b';' as u16;

/// Replace inline credential values while preserving the original UTF-16 code units.
/// Returns no allocation when neither pass finds a credential.
pub fn redact_inline_secrets(source: &[u16]) -> Option<Vec<u16>> {
    let bearer = rewrite(source, starts_bearer, match_bearer, SPACE);
    let named = bearer.as_deref().unwrap_or(source);
    if !named.iter().any(|&unit| matches!(unit, COLON | EQUALS)) {
        return bearer;
    }
    rewrite(named, starts_credential, match_named_credential, EQUALS).or(bearer)
}

fn rewrite(
    source: &[u16],
    could_start: impl Fn(u16) -> bool,
    match_value: impl Fn(&[u16], usize) -> Option<Range<usize>>,
    replacement_prefix: u16,
) -> Option<Vec<u16>> {
    let mut output = None;
    let mut copied = 0;
    let mut position = 0;
    while let Some(&unit) = source.get(position) {
        let at_word_start = could_start(unit)
            && position
                .checked_sub(1)
                .and_then(|left| source.get(left))
                .is_none_or(|&left| !is_word(left));
        if !at_word_start {
            position += 1;
            continue;
        }
        let Some(Range { start, end }) = match_value(source, position) else {
            position += 1;
            continue;
        };
        let replaced = output.get_or_insert_with(|| Vec::with_capacity(source.len()));
        replaced.extend_from_slice(source.get(copied..start)?);
        replaced.extend(iter::once(replacement_prefix).chain(REDACTED.encode_utf16()));
        copied = end;
        position = end;
    }
    let mut replaced = output?;
    replaced.extend_from_slice(source.get(copied..)?);
    Some(replaced)
}

fn match_bearer(source: &[u16], position: usize) -> Option<Range<usize>> {
    let start = consume_word(source, position, BEARER)?;
    let payload = consume_while(source, start, is_js_whitespace);
    let end = consume_while(source, payload, bearer_token_unit);
    (start < payload && payload < end).then_some(start..end)
}

fn match_named_credential(source: &[u16], position: usize) -> Option<Range<usize>> {
    let start = named_start(source, position)?;
    let delimiter = consume_while(source, start, is_js_whitespace);
    if !matches!(source.get(delimiter), Some(&COLON | &EQUALS)) {
        return None;
    }
    let payload = consume_while(source, delimiter + 1, is_js_whitespace);
    let end = consume_while(source, payload, named_payload_unit);
    (payload < end).then_some(start..end)
}

fn named_start(source: &[u16], position: usize) -> Option<usize> {
    if !starts_credential(*source.get(position)?) {
        return None;
    }
    CREDENTIAL_NAMES
        .iter()
        .find_map(|&(head, tail)| consume_name(source, position, head, tail))
}

fn named_payload_unit(unit: u16) -> bool {
    !is_js_whitespace(unit) && !matches!(unit, COMMA | SEMICOLON)
}

fn consume_name(source: &[u16], position: usize, head: &[u8], tail: &[u8]) -> Option<usize> {
    let end = consume_word(source, position, head)?;
    if tail.is_empty() {
        return Some(end);
    }
    let start = end + usize::from(matches!(source.get(end), Some(&DASH | &UNDERSCORE)));
    consume_word(source, start, tail)
}

fn consume_word(source: &[u16], start: usize, word: &[u8]) -> Option<usize> {
    source
        .get(start..start + word.len())?
        .iter()
        .zip(word)
        .all(|(&unit, letter)| u8::try_from(unit).is_ok_and(|byte| byte.eq_ignore_ascii_case(letter)))
        .then_some(start + word.len())
}

fn consume_while(source: &[u16], start: usize, allowed: fn(u16) -> bool) -> usize {
    start
        + source
            .get(start..)
            .unwrap_or_default()
            .iter()
            .take_while(|&&unit| allowed(unit))
            .count()
}

fn is_word(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn starts_bearer(unit: u16) -> bool {
    unit == u16::from(b'b') || unit == u16::from(b'B')
}

fn starts_credential(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|byte| matches!(byte.to_ascii_lowercase(), b'a' | b'p' | b'r' | b'i' | b'c' | b's'))
}

fn bearer_token_unit(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_alphanumeric() || b"._~+/=-".contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::redact_inline_secrets;

    #[test]
    fn applies_bearer_then_named_rules_with_original_prefix_casing() {
        let source = "Authorization:Bearer a._~+/=-; Api_Key\u{feff}:\u{202f}secret";
        let expected = "Authorization=[REDACTED] [REDACTED]; Api_Key=[REDACTED]";
        assert_eq!(
            redact_inline_secrets(&source.encode_utf16().collect::<Vec<_>>()),
            Some(expected.encode_utf16().collect())
        );
    }

    #[test]
    fn copies_non_matching_surrogates_and_uses_legacy_word_boundaries() {
        let mut source: Vec<_> = "xBearer untouched épassword=secret ".encode_utf16().collect();
        source.push(0xd800);
        let mut expected: Vec<_> = "xBearer untouched épassword=[REDACTED] ".encode_utf16().collect();
        expected.push(0xd800);
        assert_eq!(redact_inline_secrets(&source), Some(expected));
    }
}
