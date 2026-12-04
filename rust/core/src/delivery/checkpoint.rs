use std::collections::HashSet;

const MASK_BOUNDARY: u8 = 3;
const REQUIRED: u8 = 4;
const COMPLETE: u8 = 8;

/// Assemble checkpoint facts from private row flags. JS owns the row objects.
pub fn delivery_checkpoint_facts(rows: &[u8], sealed: bool) -> u32 {
    if sealed {
        return 3;
    }
    let mut complete = true;
    let mut required_complete = true;
    let mut weakest = None;
    for &row in rows {
        let accepted = row & COMPLETE != 0;
        complete &= accepted;
        if row & REQUIRED != 0 {
            required_complete &= accepted;
            let rank = row & MASK_BOUNDARY;
            weakest = Some(weakest.map_or(rank, |previous: u8| previous.min(rank)));
        }
    }
    let status = if complete { 2 } else { u32::from(required_complete) };
    let boundary = if required_complete { weakest.unwrap_or(0) } else { 0 };
    status | (u32::from(required_complete) << 2) | (u32::from(complete) << 3) | (u32::from(boundary) << 4)
}

fn take_id(words: &[u16]) -> Option<(&[u16], &[u16])> {
    let (&length, tail) = words.split_first()?;
    tail.split_at_checked(usize::from(length))
}

/// Match length-prefixed UTF-16 identifiers in one namespace.
pub fn delivery_ack_ids(mut allowed: &[u16], mut proposed: &[u16]) -> bool {
    let mut available = HashSet::new();
    while !allowed.is_empty() {
        let Some((id, rest)) = take_id(allowed) else {
            return false;
        };
        available.insert(id);
        allowed = rest;
    }
    while !proposed.is_empty() {
        let Some((id, rest)) = take_id(proposed) else {
            return false;
        };
        if !available.remove(id) {
            return false;
        }
        proposed = rest;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{delivery_ack_ids, delivery_checkpoint_facts};

    #[test]
    fn checkpoints_only_claim_durability_for_the_completed_required_set() {
        assert_eq!(delivery_checkpoint_facts(&[], false), 14);
        assert_eq!(delivery_checkpoint_facts(&[10, 9], false), 14);
        assert_eq!(delivery_checkpoint_facts(&[14, 13, 2], false), 21);
        assert_eq!(delivery_checkpoint_facts(&[14, 13], false), 30);
        assert_eq!(delivery_checkpoint_facts(&[14, 5], false), 0);
        assert_eq!(delivery_checkpoint_facts(&[14, 13], true), 3);
    }

    #[test]
    fn accepts_reordered_subset_and_rejects_duplicate_foreign_or_truncated_ids() {
        let allowed = [2, 0xd800, 0, 1, 0xfffd];
        assert!(delivery_ack_ids(&allowed, &[1, 0xfffd, 2, 0xd800, 0]));
        assert!(delivery_ack_ids(&allowed, &[]));
        assert!(!delivery_ack_ids(&allowed, &[1, 0xfffd, 1, 0xfffd]));
        assert!(!delivery_ack_ids(&allowed, &[2, 0xfffd, 0]));
        assert!(!delivery_ack_ids(&allowed, &[2, 0xd800]));
        assert!(!delivery_ack_ids(&[2, 0xd800], &[]));
    }
}
