use super::{Error, FinishReason, finish, json};

#[test]
fn exceptional_endings_keep_their_meaning() {
    for (kind, expected) in [
        ("content-filter", "CONTENT_FILTER"),
        ("refusal", "REFUSAL"),
        ("pause_turn", "PAUSE_TURN"),
        ("error", "MODEL_ERROR"),
        ("custom", "UNKNOWN_FINISH"),
    ] {
        assert!(matches!(finish(FinishReason::new(kind)), Err(Error::Model {code, ..}) if code == expected));
    }
    let mut reason = FinishReason::new("error");
    let failure = json!({"code":"SERVER","message":"offline","retryable":false,"status":500});
    reason.fields.insert("failure".into(), failure);
    assert!(
        matches!(finish(reason), Err(Error::Model {code, message, status:Some(500), retryable:false, ..})
        if code == "SERVER" && message == "offline")
    );
}
