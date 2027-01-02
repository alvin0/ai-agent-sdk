use crate::{accounting::is_safe_integer, js_text::is_js_whitespace};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Field {
    MaxTurns,
    MaxTokens,
    ContextWindow,
    InputModalities,
    MaxToolCalls,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Read {
    Present,
    Auto,
    Integer,
    Minimum,
    Empty,
    Duplicates,
}

pub(crate) fn invalid_modalities<E>(empty: bool, duplicate: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
    if empty { Ok(true) } else { duplicate() }
}

/// Validate the scalar options in their public read order. A callback for a
/// single fact may observe a getter or JavaScript's relational coercion.
pub fn first_invalid<E>(mut read: impl FnMut(Field, Read) -> Result<f64, E>) -> Result<u32, E> {
    for field in [
        Field::MaxTurns,
        Field::MaxTokens,
        Field::ContextWindow,
        Field::InputModalities,
        Field::MaxToolCalls,
    ] {
        if read(field, Read::Present)? == 0.0 {
            continue;
        }
        let invalid = if field == Field::InputModalities {
            invalid_modalities(read(field, Read::Empty)? != 0.0, || {
                read(field, Read::Duplicates).map(|v| v != 0.0)
            })?
        } else {
            !valid_limit(field, &mut read)?
        };
        if invalid {
            return Ok(field as u32 + 1);
        }
    }
    Ok(0)
}

fn valid_limit<E>(field: Field, read: &mut impl FnMut(Field, Read) -> Result<f64, E>) -> Result<bool, E> {
    if matches!(field, Field::MaxTurns | Field::MaxToolCalls) && read(field, Read::Auto)? != 0.0 {
        return Ok(true);
    }
    let integer = read(field, Read::Integer)?;
    let valid_integer = if field == Field::MaxToolCalls {
        integer.is_finite() && integer.fract() == 0.0
    } else {
        is_safe_integer(integer)
    };
    if !valid_integer {
        return Ok(false);
    }
    let minimum = read(field, Read::Minimum)?;
    Ok(minimum.is_nan() || minimum >= 1.0)
}

/// Validate a per-invocation output ceiling before starting a run.
pub(crate) fn invocation_output(tokens: Option<f64>) -> Result<(), &'static str> {
    if tokens.is_some_and(crate::tool::definition::positive_safe_integer) {
        Ok(())
    } else {
        Err("Runtime invocation maxTokens must be a positive safe integer")
    }
}

pub fn valid_text(units: &[u16], identifier: bool) -> bool {
    valid_units(units.iter().copied(), identifier)
}

pub(crate) fn valid_units(mut units: impl Iterator<Item = u16>, identifier: bool) -> bool {
    if !identifier {
        return units.any(|unit| !is_js_whitespace(unit));
    }
    let ascii = |unit| u8::try_from(unit).ok();
    let Some(head) = units.next() else {
        return false;
    };
    ascii(head).is_some_and(|value| value.is_ascii_alphabetic())
        && units
            .all(|unit| ascii(unit).is_some_and(|value| value.is_ascii_alphanumeric() || matches!(value, b'_' | b'-')))
}

#[cfg(test)]
mod tests {
    use super::{Field, Read, first_invalid, valid_text};

    #[test]
    fn reads_the_minimum_operand_only_after_the_integer_check() {
        let mut calls = Vec::new();
        let result = first_invalid::<()>(|field, read| {
            calls.push((field, read));
            Ok(match read {
                Read::Present => 1.0,
                Read::Integer => f64::NAN,
                _ => 0.0,
            })
        });
        assert_eq!(result, Ok(1));
        assert_eq!(
            calls,
            [
                (Field::MaxTurns, Read::Present),
                (Field::MaxTurns, Read::Auto),
                (Field::MaxTurns, Read::Integer)
            ]
        );
    }

    #[test]
    fn preserves_ascii_identifier_and_ecmascript_whitespace_rules() {
        assert!(valid_text(&[65, 95, 48, 45], true));
        assert!(!valid_text(&[65, 10], true));
        assert!(!valid_text(&[0xe9, 65], true));
        assert!(!valid_text(&[0xfeff, 0xa0], false));
        assert!(valid_text(&[0xd800], false));
    }
}
