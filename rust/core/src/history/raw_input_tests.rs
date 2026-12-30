use super::HistoryIndex;

#[test]
fn terminal_waits_for_missing_classes_unless_the_prefix_is_complete() {
    let mut index = HistoryIndex::default();
    assert_eq!(index.terminal_input_state(false), 0);
    assert_eq!(index.terminal_input_state(true), 1);
    assert_eq!(index.record_terminal_input_range(6, &[2, 4, 3], false), Some(0));
    assert_eq!(index.terminal_input_state(true), 1);
    assert!(index.task_changed_since(8));
    assert_eq!(index.record_terminal_input_range(0, &[1], false), Some(1));

    let mut human_only = HistoryIndex::default();
    assert_eq!(human_only.record_terminal_input_range(0, &[0, 1, 3], false), Some(0));
    assert_eq!(human_only.terminal_input_state(true), 2);
}

#[test]
fn terminal_and_steering_queries_share_ordered_raw_positions() {
    let mut index = HistoryIndex::default();
    assert_eq!(index.record_user_input_range(4, &[2, 4, 1, 0, 4, 3], 9), Some(true));
    assert_eq!(index.terminal_input_state(false), 1);
    assert_eq!(index.record_terminal_input_range(10, &[0, 1, 2], false), Some(2));
    assert!(index.task_changed_since(12));

    index.record_message(12);
    let mut fork = index.clone();
    fork.remove_targets(&[12]);
    assert_eq!(fork.record_terminal_input_range(1, &[4, 1], false), Some(2));
    assert_eq!(fork.record_terminal_input_range(14, &[4], false), Some(1));
    assert!(!fork.task_changed_since(13));
    assert_eq!(index.terminal_input_state(false), 2);
}

#[test]
fn terminal_rejects_an_invalid_batch_without_recording_either_class() {
    let mut index = HistoryIndex::default();
    assert_eq!(index.record_terminal_input_range(0, &[4], true), Some(1));
    assert_eq!(index.record_terminal_input_range(1, &[1, u8::MAX], false), None);
    assert_eq!(index.record_terminal_input_range(u32::MAX - 1, &[1, 4], true), None);
    assert_eq!(index.terminal_input_state(false), 0);
    assert_eq!(index.terminal_input_state(true), 1);
    assert!(!index.task_changed_since(0));
}

#[test]
fn non_ascii_input_batches_are_rejected_before_recording() {
    let mut index = HistoryIndex::default();
    assert_eq!(index.record_user_input_range(0, "\u{00E9}\u{0001}".as_bytes(), 0), None);
    assert_eq!(index.record_user_input_range(0, &[1, u8::MAX], 0), None);
    assert!(!index.task_changed_since(0));
}
