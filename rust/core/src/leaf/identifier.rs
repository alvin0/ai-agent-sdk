//! Draw receipts for host-provided cryptographic entropy.
use super::constants::{PLATFORM_MAX_RANDOM_BYTES, PLATFORM_RANDOM_ATTEMPTS};
use serde_json::{Map, Value};

const DRAW_BYTES: usize = 80;

/// Identifiers one host draw supplies together, in byte order.
struct Group {
    ids: &'static [&'static str],
    spans: &'static [&'static str],
}

impl Group {
    fn named(layout: &str) -> Option<Self> {
        let (ids, spans): (&[_], &[_]) = match layout {
            "model" => (&["modelCallId"], &["spanId"]),
            "turn" => (
                &["runId", "traceId", "firstModel.modelCallId"],
                &["firstModel.spanId", "spanId"],
            ),
            "member" => (
                &["runId", "traceId", "reportTraceId", "firstModel.modelCallId"],
                &["parentSpanId", "firstModel.spanId"],
            ),
            _ => return None,
        };
        Some(Self { ids, spans })
    }

    fn parts(&self) -> impl Iterator<Item = (&'static str, usize)> + '_ {
        let ids = self.ids.iter().map(|&name| (name, 16));
        ids.chain(self.spans.iter().map(|&name| (name, 8)))
    }
}

/// One Latin-1 code point per byte, with no borrowed JS backing store. An
/// empty receipt requests another draw. No draw may supply an all-zero ID.
pub fn random_draw(draw: &str, layout: &str, attempt: u32) -> Option<String> {
    if !(1..=PLATFORM_RANDOM_ATTEMPTS).contains(&attempt) || draw.len() > 2 * DRAW_BYTES {
        return None;
    }
    let mut bytes = [0u8; DRAW_BYTES];
    let mut count = 0;
    for value in draw.chars() {
        *bytes.get_mut(count)? = u8::try_from(value).ok()?;
        count += 1;
    }
    let data = bytes.get(..count)?;
    let again = || (attempt < PLATFORM_RANDOM_ATTEMPTS).then(String::new);
    if let Some(group) = Group::named(layout) {
        if group.parts().map(|(_, size)| size).sum::<usize>() != count {
            return None;
        }
        return match identities(&group, data) {
            Some(ids) => Some(ids.to_string()),
            None => again(),
        };
    }
    if layout == "platform" {
        let size = u32::try_from(count).ok()?;
        if !(1..=PLATFORM_MAX_RANDOM_BYTES).contains(&size) {
            return None;
        }
    } else if !matches!((count, layout), (8, "hex" | "raw") | (16, "hex" | "raw" | "uuid")) {
        return None;
    }
    if zero(data) {
        return again();
    }
    Some(match layout {
        "raw" => draw.to_owned(),
        "uuid" => random_id(&encode(data)),
        _ => encode(data),
    })
}

fn identities(group: &Group, mut data: &[u8]) -> Option<Value> {
    let mut ids = Map::new();
    let mut first = Map::new();
    for (name, size) in group.parts() {
        let (id, rest) = data.split_at_checked(size)?;
        data = rest;
        if zero(id) {
            return None;
        }
        match name.strip_prefix("firstModel.") {
            Some(name) => first.insert(name.to_owned(), encode(id).into()),
            None => ids.insert(name.to_owned(), encode(id).into()),
        };
    }
    if !first.is_empty() {
        ids.insert("firstModel".to_owned(), first.into());
    }
    Some(ids.into())
}

fn zero(data: &[u8]) -> bool {
    data.iter().all(|&byte| byte == 0)
}

pub(crate) fn encode(data: &[u8]) -> String {
    fn digit(value: u8) -> char {
        char::from(if value < 10 { b'0' + value } else { b'a' + (value - 10) })
    }
    let mut result = String::with_capacity(data.len() * 2);
    for &byte in data {
        result.push(digit(byte >> 4));
        result.push(digit(byte & 15));
    }
    result
}

/// A version 4 UUID laid out from 16 random bytes of hex.
pub(crate) fn random_id(hex: &str) -> String {
    let part = |range: std::ops::Range<usize>| hex.get(range).unwrap_or_default();
    let nibble = hex
        .get(16..17)
        .and_then(|digit| u8::from_str_radix(digit, 16).ok())
        .unwrap_or_default();
    let variant = (nibble & 3) | 8;
    format!(
        "{}-{}-4{}-{variant:x}{}-{}",
        part(0..8),
        part(8..12),
        part(13..16),
        part(17..20),
        hex.get(20..).unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::{PLATFORM_RANDOM_ATTEMPTS, random_draw};

    #[test]
    fn bounded_draws_and_byte_order() {
        for attempt in 1..PLATFORM_RANDOM_ATTEMPTS {
            assert_eq!(random_draw(&"\0".repeat(8), "hex", attempt).as_deref(), Some(""));
        }
        assert_eq!(random_draw(&"\0".repeat(16), "uuid", PLATFORM_RANDOM_ATTEMPTS), None);
        assert_eq!(random_draw("ÿabcdefg", "hex", 1).as_deref(), Some("ff61626364656667"));
        assert_eq!(random_draw("Āabcdefg", "hex", 1), None);
        assert_eq!(
            random_draw("ÿabcdefghijklmno", "uuid", 1).as_deref(),
            Some("ff616263-6465-4667-a869-6a6b6c6d6e6f")
        );
    }

    fn text(packet: &str, path: &str) -> String {
        let value: serde_json::Value = serde_json::from_str(packet).unwrap_or_default();
        value
            .pointer(path)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    #[test]
    fn groups_fill_every_identifier_and_redraw_when_one_is_zero() {
        let draw: String = (1..=80u8).map(char::from).collect();
        let member = random_draw(&draw, "member", 1).unwrap_or_default();
        assert_eq!(text(&member, "/runId"), "0102030405060708090a0b0c0d0e0f10");
        assert_eq!(
            text(&member, "/firstModel/modelCallId"),
            "3132333435363738393a3b3c3d3e3f40"
        );
        assert_eq!(text(&member, "/parentSpanId"), "4142434445464748");
        assert_eq!(text(&member, "/firstModel/spanId"), "494a4b4c4d4e4f50");
        let turn: String = (1..=64u8).map(char::from).collect();
        let turn = random_draw(&turn, "turn", 1).unwrap_or_default();
        assert_eq!(text(&turn, "/firstModel/spanId"), "3132333435363738");
        assert_eq!(text(&turn, "/spanId"), "393a3b3c3d3e3f40");
        let zero_span = format!("{}{}", "a".repeat(16), "\0".repeat(8));
        assert_eq!(random_draw(&zero_span, "model", 1).as_deref(), Some(""));
        assert_eq!(random_draw(&zero_span, "model", PLATFORM_RANDOM_ATTEMPTS), None);
        assert_eq!(random_draw(&zero_span, "turn", 1), None);
    }
}
