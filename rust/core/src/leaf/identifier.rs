//! Draw receipts for host-provided cryptographic entropy.
use super::constants::PLATFORM_RANDOM_ATTEMPTS;

/// One Latin-1 code point per byte, with no borrowed JS backing store.
pub fn random_draw(draw: &str, uuid: bool, attempt: u32) -> Option<String> {
    if !(1..=PLATFORM_RANDOM_ATTEMPTS).contains(&attempt) || draw.len() > 32 {
        return None;
    }
    let mut bytes = [0u8; 16];
    let mut count = 0;
    for value in draw.chars() {
        *bytes.get_mut(count)? = u8::try_from(value).ok()?;
        count += 1;
    }
    if !matches!(count, 8 | 16) || (uuid && count != 16) {
        return None;
    }
    let data = bytes.get(..count)?;
    if data.iter().all(|&byte| byte == 0) {
        return (attempt < PLATFORM_RANDOM_ATTEMPTS).then(String::new);
    }
    let hex = encode(data);
    Some(if uuid { random_id(&hex) } else { hex })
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
            assert_eq!(random_draw(&"\0".repeat(8), false, attempt).as_deref(), Some(""));
        }
        assert_eq!(random_draw(&"\0".repeat(16), true, PLATFORM_RANDOM_ATTEMPTS), None);
        assert_eq!(random_draw("ÿabcdefg", false, 1).as_deref(), Some("ff61626364656667"));
        assert_eq!(random_draw("Āabcdefg", false, 1), None);
        assert_eq!(
            random_draw("ÿabcdefghijklmno", true, 1).as_deref(),
            Some("ff616263-6465-4667-a869-6a6b6c6d6e6f")
        );
    }
}
