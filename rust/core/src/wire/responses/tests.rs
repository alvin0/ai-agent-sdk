use super::{ResponsesError, ResponsesStream, replay_content, replay_summary};

#[test]
fn first_seen_flush_and_terminal_tool_signal() -> Result<(), ResponsesError> {
    let mut stream = ResponsesStream::new(true);
    assert_eq!(stream.open(1)?, 0);
    assert_eq!(stream.complete(), 2);
    assert_eq!(stream.open(2)?, 1);
    assert_eq!(stream.complete(), 1);
    assert_eq!(stream.recover_text()?, 2);
    assert_eq!(stream.open(4), Err(ResponsesError::InvalidItemKind));
    assert_eq!(stream.open(0)?, 3);
    Ok(())
}

#[test]
fn summary_and_content_handle_omitted_part_keys_differently() -> Result<(), ResponsesError> {
    let mut stream = ResponsesStream::new(false);
    let item = stream.open(1)?;
    assert!(!stream.reasoning_delta(item, 13)?);
    assert!(!stream.reasoning_delta(item, 1)?);
    assert!(!stream.reasoning_delta(item, 13)?);
    assert!(stream.reasoning_delta(item, 13)?);
    assert!(!stream.reasoning_delta(item, 14)?);
    assert!(!stream.reasoning_delta(item, 2)?);
    assert!(stream.reasoning_delta(item, 14)?);
    assert_eq!(stream.reasoning_done(item, 2)?, 2);
    assert_eq!(stream.reasoning_done(item, 7)?, 5);
    Ok(())
}

#[test]
fn request_replay_does_not_relabel_stored_raw_content() {
    assert_eq!(replay_content(8 | 2), 0);
    assert_eq!(replay_content(8 | 2 | 1), 1);
    assert_eq!(replay_content(1), 2);
    assert_eq!(replay_summary(1 | 2 | 4), 1);
    assert_eq!(replay_summary(4), 0);
    assert_eq!(replay_summary(0), 2);
}
