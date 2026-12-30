//! Name the messages that the engine writes itself. Applications store the ids of messages, some of them in
//! columns that hold only UUIDs, so these ids have the shape of the random ones.
use sha2::{Digest, Sha256};
use std::fmt::Write;

/// The same owner and part always give the same id. The owner is unique, so the id is too.
pub(crate) fn message_id(owner: &str, part: &str) -> String {
    let digest = Sha256::new()
        .chain_update(owner.as_bytes())
        .chain_update([0])
        .chain_update(part.as_bytes())
        .finalize();
    let mut id = String::with_capacity(36);
    for (index, byte) in digest.iter().take(16).enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            id.push('-');
        }
        let byte = match index {
            6 => (byte & 0x0f) | 0x40,
            8 => (byte & 0x3f) | 0x80,
            _ => *byte,
        };
        // Writing to a string cannot fail.
        let _ = write!(id, "{byte:02x}");
    }
    id
}

#[cfg(test)]
mod tests {
    use super::message_id;

    #[test]
    fn names_each_part_with_a_stable_random_shaped_uuid() {
        let id = message_id("run", "memory");
        let parts = id.split('-').map(str::len).collect::<Vec<_>>();
        assert_eq!(parts, [8, 4, 4, 4, 12]);
        assert_eq!(id.as_bytes().get(14), Some(&b'4'));
        assert!(matches!(id.as_bytes().get(19), Some(b'8' | b'9' | b'a' | b'b')));
        assert_eq!(id, message_id("run", "memory"));
        assert_ne!(id, message_id("run", "checkpoint"));
        assert_ne!(message_id("a", "bc"), message_id("ab", "c"));
    }
}
