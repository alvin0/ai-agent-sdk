//! Diagnostic locations for text rejected by the host JSON parser.

#[derive(Clone, Copy)]
enum State {
    Value,
    End,
    ArrayFirst,
    ArrayValue,
    ArrayEnd,
    ObjectFirst,
    ObjectKey,
    ObjectColon,
    ObjectEnd,
}

#[must_use]
pub fn diagnostic_location(units: &[u16], has_bom: bool, reported_offset: f64) -> Option<[f64; 4]> {
    let length = u32::try_from(units.len()).ok()?;
    let bom = u32::from(has_bom);
    let offset = if reported_offset.is_nan() {
        f64::from(u32::try_from(error_offset(units.get(bom as usize..)?)).ok()?)
    } else {
        reported_offset
    } + f64::from(bom);

    let prefix = units.get(..bounded_index(offset.ceil(), length))?;
    let line = prefix.iter().filter(|&&unit| unit == u16::from(b'\n')).count();
    let line_start = prefix
        .iter()
        .rposition(|&unit| unit == u16::from(b'\n'))
        .map_or(0, |index| index + 1);
    let start = code_point_boundary(units, bounded_index(offset - 40.0, length.saturating_sub(80)));
    let end = code_point_boundary(units, (start + 80).min(units.len()));

    Some([
        f64::from(u32::try_from(line).ok()?) + 1.0,
        offset - f64::from(u32::try_from(line_start).ok()?) + 1.0,
        f64::from(u32::try_from(start).ok()?),
        f64::from(u32::try_from(end).ok()?),
    ])
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "An offset clamped to a u32 range is a valid nonnegative index"
)]
fn bounded_index(offset: f64, length: u32) -> usize {
    offset.max(0.0).min(f64::from(length)) as u32 as usize
}

fn code_point_boundary(units: &[u16], index: usize) -> usize {
    index
        - usize::from(
            index
                .checked_sub(1)
                .and_then(|previous| units.get(previous..=index))
                .is_some_and(|pair| matches!(pair, [first, second] if super::is_forward_pair(*first, *second))),
        )
}

pub fn error_offset(units: &[u16]) -> usize {
    scan(units).unwrap_or_else(|offset| offset)
}

/// Check the JavaScript JSON grammar over original UTF-16 code units.
pub fn scan(units: &[u16]) -> Result<usize, usize> {
    scan_tokens(units, |_, _, _| {})
}

/// JSON materialization events, with spans in the original UTF-16 input.
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum Token {
    Array = 0,
    Object = 1,
    Close = 2,
    Key = 3,
    String = 4,
    Number = 5,
    Null = 6,
    True = 7,
    False = 8,
}

pub fn scan_tokens(units: &[u16], mut emit: impl FnMut(Token, usize, usize)) -> Result<usize, usize> {
    let mut stack = vec![State::End, State::Value];
    let mut offset = 0;
    while let Some(state) = stack.pop() {
        offset = walk_units(units, offset, |unit| matches!(unit, b'\t' | b'\n' | b'\r' | b' '));
        if matches!(state, State::End) {
            return if offset == units.len() { Ok(offset) } else { Err(offset) };
        }
        let token = current(units, offset);
        let end = match (state, token) {
            (State::ArrayFirst | State::ArrayEnd, b']') | (State::ObjectFirst | State::ObjectEnd, b'}') => offset + 1,
            (State::ArrayEnd, b',') => {
                stack.push(State::ArrayValue);
                offset + 1
            }
            (State::ObjectEnd, b',') => {
                stack.push(State::ObjectKey);
                offset + 1
            }
            (State::ObjectColon, b':') => {
                stack.extend([State::ObjectEnd, State::Value]);
                offset + 1
            }
            (State::ObjectFirst | State::ObjectKey, _) => {
                stack.push(State::ObjectColon);
                string_end(units, offset)
            }
            (State::Value | State::ArrayFirst | State::ArrayValue, _) => {
                if !matches!(state, State::Value) {
                    stack.push(State::ArrayEnd);
                }
                let end = value_end(units, offset, &mut stack);
                if end == offset {
                    return Err(literal_prefix_end(units, offset));
                }
                end
            }
            _ => offset,
        };
        if end == offset {
            return Err(offset);
        }
        if let Some(token) = materialization_token(state, token) {
            emit(token, offset, end);
        }
        offset = end;
    }
    Err(offset)
}

fn materialization_token(state: State, first: u8) -> Option<Token> {
    match (state, first) {
        (State::ArrayFirst | State::ArrayEnd, b']') | (State::ObjectFirst | State::ObjectEnd, b'}') => {
            Some(Token::Close)
        }
        (State::ObjectFirst | State::ObjectKey, _) => Some(Token::Key),
        (State::Value | State::ArrayFirst | State::ArrayValue, byte) => Some(match byte {
            b'[' => Token::Array,
            b'{' => Token::Object,
            b'"' => Token::String,
            b'n' => Token::Null,
            b't' => Token::True,
            b'f' => Token::False,
            _ => Token::Number,
        }),
        _ => None,
    }
}

fn current(units: &[u16], offset: usize) -> u8 {
    units.get(offset).copied().map_or(0, ascii_token)
}

fn ascii_token(unit: u16) -> u8 {
    u8::try_from(unit).unwrap_or(u8::MAX)
}

fn walk_units(units: &[u16], offset: usize, matches: impl Fn(u8) -> bool) -> usize {
    let count = units
        .get(offset..)
        .unwrap_or_default()
        .iter()
        .take_while(|&&unit| matches(ascii_token(unit)))
        .count();
    offset + count
}

fn value_end(units: &[u16], offset: usize, stack: &mut Vec<State>) -> usize {
    match current(units, offset) {
        b'[' => {
            stack.push(State::ArrayFirst);
            offset + 1
        }
        b'{' => {
            stack.push(State::ObjectFirst);
            offset + 1
        }
        b'"' => string_end(units, offset),
        unit if literal(unit).is_some() => {
            let end = literal_prefix_end(units, offset);
            if end - offset == literal(unit).map_or(0, <[u8]>::len) {
                end
            } else {
                offset
            }
        }
        _ => number_end(units, offset),
    }
}

fn literal(unit: u8) -> Option<&'static [u8]> {
    match unit {
        b't' => Some(b"true"),
        b'f' => Some(b"false"),
        b'n' => Some(b"null"),
        _ => None,
    }
}

fn literal_prefix_end(units: &[u16], offset: usize) -> usize {
    let expected = literal(current(units, offset)).unwrap_or_default();
    let rest = units.get(offset..).unwrap_or_default();
    offset
        + rest
            .iter()
            .zip(expected)
            .take_while(|&(&unit, &byte)| unit == u16::from(byte))
            .count()
}

fn string_end(units: &[u16], offset: usize) -> usize {
    if current(units, offset) != b'"' {
        return offset;
    }
    let mut index = offset + 1;
    loop {
        match current(units, index) {
            b'"' => return index + 1,
            0..=31 => return offset,
            b'\\' => match escape_end(units, index + 1) {
                Some(end) => index = end,
                None => return offset,
            },
            _ => index += 1,
        }
    }
}

fn escape_end(units: &[u16], index: usize) -> Option<usize> {
    match current(units, index) {
        b'"' | b'/' | b'\\' | b'b' | b'f' | b'n' | b'r' | b't' => Some(index + 1),
        b'u' => units.get(index + 1..index + 5).and_then(|digits| {
            digits
                .iter()
                .all(|unit| ascii_token(*unit).is_ascii_hexdigit())
                .then_some(index + 5)
        }),
        _ => None,
    }
}

fn number_end(units: &[u16], offset: usize) -> usize {
    let start = offset + usize::from(current(units, offset) == b'-');
    let mut end = match current(units, start) {
        b'0' => start + 1,
        b'1'..=b'9' => digit_end(units, start),
        _ => return offset,
    };
    if current(units, end) == b'.' {
        let fractional_end = digit_end(units, end + 1);
        if fractional_end > end + 1 {
            end = fractional_end;
        }
    }
    if matches!(current(units, end), b'E' | b'e') {
        let start = end + 1 + usize::from(matches!(current(units, end + 1), b'+' | b'-'));
        let exponent_end = digit_end(units, start);
        if exponent_end > start {
            end = exponent_end;
        }
    }
    end
}

fn digit_end(units: &[u16], offset: usize) -> usize {
    walk_units(units, offset, |unit| unit.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::{diagnostic_location, error_offset};

    #[test]
    fn follows_the_original_sticky_grammar_prefix() {
        for (text, offset) in [
            ("", 0),
            ("[1,]", 3),
            ("{\"x\": truX}", 9),
            ("{\"x\": \"\\u12Xe\"}", 6),
            ("[012]", 2),
            ("[1.2e+-]", 4),
            ("[1.]", 2),
            ("[1e]", 2),
            ("true\nnull", 5),
            ("{\"x\":\"😀\"BAD}", 9),
            ("{1:0}", 1),
        ] {
            assert_eq!(
                error_offset(&text.encode_utf16().collect::<Vec<_>>()),
                offset,
                "{text:?}"
            );
        }
    }

    #[test]
    fn uses_utf16_offsets_and_keeps_the_excerpt_on_code_point_boundaries() {
        let units: Vec<_> = "\u{feff}{\n \"a\": [1 2]}".encode_utf16().collect();
        assert_eq!(
            diagnostic_location(&units, true, f64::NAN),
            Some([2.0, 10.0, 0.0, 15.0])
        );
        assert_eq!(
            diagnostic_location(&units, true, f64::INFINITY),
            Some([2.0, f64::INFINITY, 0.0, 15.0])
        );
        let units: Vec<_> = format!("a{}!", "😀".repeat(60)).encode_utf16().collect();
        assert_eq!(diagnostic_location(&units, false, 80.0), Some([1.0, 81.0, 39.0, 119.0]));
    }
}
