use super::{Captured, HistoryEvent, Ordered};

#[test]
fn caller_order_and_typed_payload_round_trip_together() -> serde_json::Result<()> {
    for packet in [
        concat!(
            r#"{"usage":{"x":1,"reasoningTokens":null,"cacheWriteTokens":3,"inputTokens":4,"#,
            r#""y":{},"totalTokens":5,"outputTokens":1,"cacheReadTokens":2},"message":{"a":1,"#,
            r#""content":[{"text":"a","type":"text"},{"type":"text","text":"b"}],"b":2,"#,
            r#""role":"assistant"},"interrupted":false,"omittedImages":1,"kind":"assistant"}"#,
        ),
        concat!(
            r#"{"result":{"content":[],"additionalContext":[{"text":"x","type":"text"}],"#,
            r#""meta":null,"concludesTurn":false,"value":null,"isError":true,"#,
            r#""error":{"message":"why","code":"BAD"}},"message":{"content":[],"role":"user"},"#,
            r#""callId":"x","kind":"tool-result"}"#,
        ),
        r#"{"at":"now","compactionId":"c","trigger":"manual","kind":"compaction-start"}"#,
        r#"{"originalSeq":1,"charsAfter":2,"charsBefore":4,"callId":"c","kind":"compaction-prune"}"#,
        concat!(
            r#"{"model":"offline","usage":null,"compactionId":"c","shadowedSeqs":[1],"#,
            r#""summary":"short","provider":"test","estimatedTokensAfter":2.5,"#,
            r#""estimatedTokensBefore":3.5,"kind":"compaction-summary"}"#,
        ),
        concat!(
            r#"{"error":null,"cooldownSteps":2,"thresholdTokens":1.5,"#,
            r#""estimatedNonCompactableTokens":2.5,"status":"completed","compactionId":"c","#,
            r#""at":"now","backoffReason":"low-savings","kind":"compaction-end"}"#,
        ),
    ] {
        // The legacy internally tagged decoder buffers decimals as private
        // number maps with arbitrary_precision enabled. Compare typed data
        // using integer estimates, then check the original decimals exactly.
        let integral = packet.replace(".5,", ",");
        let typed: HistoryEvent = serde_json::from_str(&integral)?;
        let other: Captured<HistoryEvent> = serde_json::from_str(&integral)?;
        assert_eq!(serde_json::to_string(&other.value)?, serde_json::to_string(&typed)?);
        let read: Captured<HistoryEvent> = serde_json::from_str(packet)?;
        assert_eq!(serde_json::to_string(&Ordered(&read.value, &read.keys))?, packet);
        let mut direct = vec![b'{'];
        super::event::write_json(&read.value, &read.keys, &mut direct)?;
        direct.push(b'}');
        assert_eq!(direct, packet.as_bytes());
    }
    Ok(())
}

#[test]
fn duplicate_and_wrong_variant_fields_are_rejected() {
    for packet in [
        r#"{"kind":"user","kind":"user","message":{"role":"user","content":[]}}"#,
        r#"{"message":{"role":"user","content":[],"role":"user"},"kind":"user"}"#,
        r#"{"message":{"role":"user","content":[]},"usage":null,"kind":"user"}"#,
    ] {
        assert!(serde_json::from_str::<Captured<HistoryEvent>>(packet).is_err());
    }
}
