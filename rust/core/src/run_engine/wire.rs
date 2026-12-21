//! The common JSON transport used by both SDK carriers.
mod measure;
use super::{AgentRun, Fault, Step};
use crate::js_json_utf16;
pub(super) use measure::message_bytes;
use serde::{Serialize, de::DeserializeOwned};
use std::fmt::{self, Display, Formatter};

#[derive(Debug)]
pub enum WireFault {
    Input(serde_json::Error),
    Run(Fault),
    Output(serde_json::Error),
}

impl Display for WireFault {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(error) => write!(formatter, "Invalid agent run input: {error}"),
            Self::Run(error) => error.fmt(formatter),
            Self::Output(error) => write!(formatter, "Cannot encode agent run step: {error}"),
        }
    }
}

impl std::error::Error for WireFault {}

pub struct JsonRun(AgentRun, super::around_detached::Transfers);

impl JsonRun {
    pub fn new(config: &str) -> Result<Self, WireFault> {
        let config = decode(config)?;
        Ok(Self(
            AgentRun::new(config).map_err(WireFault::Run)?,
            super::around_detached::Transfers::default(),
        ))
    }

    pub fn start(&mut self) -> Result<String, WireFault> {
        let step = self.0.start();
        self.publish(step)
    }

    pub fn resume(&mut self, completions: &str) -> Result<String, WireFault> {
        let replies = super::session::decode::batch(completions, self.0.model_pending())?;
        let step = self.0.resume(replies);
        self.publish(step)
    }

    pub fn abort(&mut self) -> Result<String, WireFault> {
        let step = self.0.abort();
        self.publish(step)
    }

    pub fn take_detached_around(&mut self, id: f64) -> Result<super::Detached, WireFault> {
        self.1.claim(id)
    }

    fn publish(&mut self, step: Result<Step, Fault>) -> Result<String, WireFault> {
        let mut step = step.map_err(WireFault::Run)?;
        if let Some(ticket) = &mut step.detached_around {
            self.1.retain(ticket)?;
        }
        encode(&step)
    }
}

pub(super) fn decode<T: DeserializeOwned>(input: &str) -> Result<T, WireFault> {
    serde_json::from_str(&js_json_utf16::encode(input)).map_err(WireFault::Input)
}

pub(super) fn encode(value: &impl Serialize) -> Result<String, WireFault> {
    serde_json::to_string(value)
        .map(|output| js_json_utf16::decode_with(output, true))
        .map_err(WireFault::Output)
}

/// Measure bytes and UTF-16 units after ECMAScript normalizes JSON numbers.
pub(super) fn history_width(value: &impl Serialize) -> Result<(usize, usize), WireFault> {
    let encoded = encode(value)?;
    Ok(encoded_width(&encoded))
}

pub(super) fn encoded_width(encoded: &str) -> (usize, usize) {
    number_widths(encoded, encoded.encode_utf16().count(), encoded.len())
}

pub(crate) fn encoded_bytes(encoded: &str) -> usize {
    let bytes = encoded.len();
    number_widths(encoded, bytes, bytes).1
}

// A quoted payload can be hundreds of kilobytes. Search for its delimiter
// with the standard library byte search. Only a closing quote with an even
// run of preceding backslashes can end the literal.
fn after_literal(mut text: &str) -> &str {
    while let Some((before, after)) = text.split_once('"') {
        if before
            .bytes()
            .rev()
            .take_while(|b| *b == b'\\')
            .count()
            .is_multiple_of(2)
        {
            return after;
        }
        text = after;
    }
    ""
}

fn number_widths(mut text: &str, mut units: usize, mut bytes: usize) -> (usize, usize) {
    while let Some(&next) = text.as_bytes().first() {
        if next == b'"' {
            text = after_literal(text.get(1..).unwrap_or_default());
            continue;
        }
        if !matches!(next, b'-' | b'0'..=b'9') {
            text = text.get(1..).unwrap_or_default();
            continue;
        }
        let mut integer = true;
        let width = text
            .bytes()
            .skip(1)
            .take_while(|byte| {
                if byte.is_ascii_digit() {
                    return true;
                }
                let exponent_or_fraction = matches!(byte, b'.' | b'E' | b'e' | b'+' | b'-');
                integer &= !exponent_or_fraction;
                exponent_or_fraction
            })
            .count()
            + 1;
        let (number, rest) = text.split_at(width);
        if !(integer && width <= 15 && number != "-0")
            && let Ok(parsed) = number.parse::<f64>()
        {
            let js = json_number_width(parsed);
            units = units - width + js;
            bytes = bytes - width + js;
        }
        text = rest;
    }
    (units, bytes)
}

fn json_number_width(number: f64) -> usize {
    if number.is_finite() {
        ryu_js::Buffer::new().format(number).len()
    } else {
        4 // JSON.stringify emits null.
    }
}

#[cfg(test)]
mod tests {
    use super::{WireFault, history_width};
    use serde_json::{Value, json};

    fn baseline(value: &Value) -> (usize, usize) {
        let mut text = String::new();
        crate::js_json::write_value(value, &mut text, crate::js_json::js_number);
        let text = crate::js_json_utf16::decode_with(text, true);
        (text.encode_utf16().count(), text.len())
    }

    #[test]
    fn escaped_quotes_do_not_hide_following_numbers() -> Result<(), WireFault> {
        for count in 0..128 {
            let prefix = "\\".repeat(count);
            let data = json!([prefix, 1.2e-7, format!("{prefix}\"-0.123🧪"), 1e21, -0.0]);
            assert_eq!(history_width(&data)?, baseline(&data));
        }
        Ok(())
    }

    #[test]
    fn preserves_js_widths_without_materializing_a_second_tree() -> Result<(), WireFault> {
        let edge = [
            -0.0,
            1.0,
            1e-8,
            1e-7,
            1e-6,
            1e20,
            1e21,
            f64::MAX,
            f64::MIN,
            f64::MIN_POSITIVE,
            f64::from_bits(1),
        ];
        for exponent in (-323..=308).map(|exponent| 10f64.powi(exponent)).chain(edge) {
            let value = json!({
                "nonBmp": "a🧪\"123",
                "floats": [exponent, -exponent],
                "key-order": { "10": 9_007_199_254_740_993_u64, "2": u64::MAX },
            });
            assert_eq!(history_width(&value)?, baseline(&value));
        }
        let value = json!({"isolated": crate::js_json_utf16::from_units([0xd800, 0x20, 0xdc00])});
        assert_eq!(history_width(&value)?, baseline(&value));
        Ok(())
    }
}
