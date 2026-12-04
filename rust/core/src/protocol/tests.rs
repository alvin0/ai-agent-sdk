use super::{Admission, ChunkKind, StreamAdmission};

#[test]
fn exact_limits_and_error_precedence() {
    let mut both = StreamAdmission::new(1.0, 4.0);
    assert_eq!(both.accept(4.0, ChunkKind::Finish, 0.0), Admission::Publish);
    assert_eq!(both.accept(1.0, ChunkKind::Other, 0.0), Admission::EventLimit);

    let mut bytes = StreamAdmission::new(f64::INFINITY, 4.0);
    assert_eq!(bytes.accept(4.0, ChunkKind::Finish, 0.0), Admission::Publish);
    assert_eq!(bytes.accept(1.0, ChunkKind::Other, 0.0), Admission::ByteLimit);

    let mut terminal = StreamAdmission::new(f64::INFINITY, 4.0);
    assert_eq!(terminal.accept(2.0, ChunkKind::Finish, 0.0), Admission::Publish);
    assert_eq!(terminal.accept(2.0, ChunkKind::Other, 0.0), Admission::AfterFinish);
}

#[test]
fn suppression_only_affects_deltas_and_still_uses_budget() {
    let mut stream = StreamAdmission::new(5.0, f64::INFINITY);
    let last_js_index = 9_007_199_254_740_991.0;

    assert_eq!(stream.accept(1.0, ChunkKind::BlockDelta, -0.0), Admission::Publish);
    assert_eq!(stream.accept(1.0, ChunkKind::BlockEnd, -0.0), Admission::Publish);
    assert_eq!(stream.accept(1.0, ChunkKind::BlockEnd, 0.0), Admission::Publish);
    assert_eq!(
        stream.accept(1.0, ChunkKind::BlockDelta, last_js_index),
        Admission::Publish
    );
    assert_eq!(stream.accept(1.0, ChunkKind::BlockDelta, 0.0), Admission::Suppress);
    assert_eq!(stream.accept(1.0, ChunkKind::Finish, 0.0), Admission::EventLimit);
}

#[test]
fn absent_indexes_share_a_key_without_overlapping_numeric_indexes() {
    let mut stream = StreamAdmission::new(f64::INFINITY, f64::INFINITY);
    assert_eq!(stream.check(1.0), Admission::Publish);
    assert_eq!(stream.observe(ChunkKind::BlockEnd, None), Admission::Publish);
    assert_eq!(
        stream.observe(ChunkKind::BlockDelta, Some(f64::NAN)),
        Admission::Publish
    );
    assert_eq!(stream.observe(ChunkKind::BlockDelta, Some(0.0)), Admission::Publish);
    assert_eq!(stream.observe(ChunkKind::BlockDelta, None), Admission::Suppress);
}

#[test]
fn settled_windows_match_serial_limits_after_finish() {
    for (event_limit, byte_limit, expected) in [
        (3.0, 8.0, Admission::EventLimit),
        (4.0, 7.0, Admission::ByteLimit),
        (4.0, 8.0, Admission::AfterFinish),
    ] {
        let mut stream = StreamAdmission::new(event_limit, byte_limit);
        assert_eq!(
            stream.check_window(1.0, 2.0),
            (event_limit - 1.0) * 65_536.0 + byte_limit - 2.0
        );
        assert_eq!(stream.observe(ChunkKind::Finish, None), Admission::Publish);
        // Two chunks of two bytes were covered by the preceding window. The
        // following check includes both and the new chunk, in that order.
        assert_eq!(stream.check_window(3.0, 6.0), -f64::from(expected as u32));
    }
}
