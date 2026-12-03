use super::safe_count;

#[derive(Debug, Default)]
struct Prefix {
    count: i32,
    has_event: bool,
    has_record: bool,
}

impl Prefix {
    fn sibling(&mut self, signed_bytes: f64) -> &mut bool {
        if signed_bytes.is_sign_negative() {
            &mut self.has_record
        } else {
            &mut self.has_event
        }
    }
}

/// The longest prefix that fits the batch's byte capacity. The caller limits the slice to the
/// item capacity. Event sizes are nonnegative and terminal record sizes have a negative sign.
/// Commas count only between siblings of the same kind. A negative result means the first item
/// cannot fit or the supplied size metadata is invalid.
pub fn delivery_batch_prefix(bytes_and_kinds: &[f64], empty_bytes: f64, max_bytes: f64) -> i32 {
    if !safe_count(empty_bytes) || !safe_count(max_bytes) {
        return -1;
    }
    let mut prefix = Prefix::default();
    let mut bytes = empty_bytes;
    for &signed_bytes in bytes_and_kinds {
        let item = signed_bytes.abs();
        if !safe_count(item) {
            return -1;
        }
        let sibling = prefix.sibling(signed_bytes);
        let next = bytes + item + if *sibling { 1.0 } else { 0.0 };
        if next > max_bytes {
            return if prefix.count == 0 { -1 } else { prefix.count };
        }
        *sibling = true;
        prefix.count = prefix.count.saturating_add(1);
        bytes = next;
    }
    prefix.count
}

/// The standalone bus accounts only event bytes. A host projects a bounded window, then
/// continues with the returned total if the entire window fits.
pub fn standalone_delivery_batch_prefix(sizes: &[f64], initial_bytes: f64, max_bytes: f64) -> [f64; 2] {
    let mut bytes = initial_bytes;
    let mut count = 0.0;
    for &size in sizes {
        let next = bytes + size;
        if next > max_bytes {
            break;
        }
        count += 1.0;
        bytes = next;
    }
    [count, bytes]
}

#[cfg(test)]
mod tests {
    use super::{delivery_batch_prefix, standalone_delivery_batch_prefix};

    #[test]
    fn standalone_uses_previous_window_bytes_without_comma_cost() {
        assert_eq!(
            standalone_delivery_batch_prefix(&[4.0, 6.0, 8.0], 0.0, 10.0),
            [2.0, 10.0]
        );
        assert_eq!(standalone_delivery_batch_prefix(&[8.0], 10.0, 17.0), [0.0, 10.0]);
        assert_eq!(standalone_delivery_batch_prefix(&[8.0], 10.0, 18.0), [1.0, 18.0]);
    }

    #[test]
    fn counts_commas_separately_for_events_and_terminal_records() {
        assert_eq!(delivery_batch_prefix(&[5.0, -2.0, 1.0, -3.0], 10.0, 19.0), 3);
        assert_eq!(delivery_batch_prefix(&[5.0, -2.0, 1.0, -3.0], 10.0, 23.0), 4);
        assert_eq!(delivery_batch_prefix(&[-5.0], 10.0, 14.0), -1);
        assert_eq!(delivery_batch_prefix(&[0.0, -0.0], 10.0, 10.0), 2);
    }
}
