#![cfg(feature = "companion-sandbox")]

use ai_agent_sdk_core::sandbox;

#[test]
fn preserves_every_isolated_utf16_surrogate_in_both_directions() -> Result<(), serde_json::Error> {
    for unit in 0xd800_u16..=0xdfff {
        let json = format!(r#"["before\u{unit:04x}after"]"#);
        let parsed = sandbox::parse_json(&json)?;
        assert_eq!(sandbox::transport_json(&parsed), json);
    }
    Ok(())
}

#[test]
fn distinguishes_literal_private_use_characters_from_tagged_surrogates() -> Result<(), serde_json::Error> {
    for character in (0xf_0000..=0xf_0800).filter_map(char::from_u32) {
        let json = serde_json::to_string(&[character, 'a', character])?;
        let parsed = sandbox::parse_json(&json)?;
        assert_eq!(sandbox::transport_json(&parsed), json);
    }
    assert_eq!(
        sandbox::parse_json(r#"["\uDB80\uDC00"]"#)?,
        sandbox::parse_json(&serde_json::to_string(&['\u{f0000}'])?)?,
    );
    Ok(())
}

#[test]
fn preserves_plain_strings_paired_surrogates_and_escaped_backslashes() -> Result<(), serde_json::Error> {
    let plain = ["policy", "café", "👩", "a\\ud800", "\n", "\t", "quoted\"text"];
    let json = serde_json::to_string(&plain)?;
    assert_eq!(sandbox::transport_json(&sandbox::parse_json(&json)?), json);
    assert_eq!(
        sandbox::parse_json(r#"["\uD83D\uDC69"]"#)?,
        sandbox::parse_json(r#"["👩"]"#)?,
    );
    Ok(())
}

#[test]
fn scalar_mode_rank_agrees_with_the_json_binding() -> Result<(), serde_json::Error> {
    use std::cmp::Ordering;

    let rank = |mode: &str| -> Result<_, serde_json::Error> {
        let input = serde_json::to_string(&[mode])?;
        sandbox::parse_json(&sandbox::call("modeAuthority", &input, |_| Ordering::Equal))
    };

    for (mode, authority) in [("read-only", 0), ("workspace-write", 1), ("danger-full-access", 2)] {
        assert_eq!(sandbox::mode_rank(mode), authority);
        assert_eq!(rank(mode)?.get("value"), Some(&serde_json::json!(authority)));
        for suffix in (0_u8..=127).map(char::from) {
            let invalid = format!("{mode}{suffix}");
            assert_eq!(sandbox::mode_rank(&invalid), -1);
            assert_eq!(rank(&invalid)?.get("value"), Some(&serde_json::json!(-1)));
        }
    }

    Ok(())
}

#[test]
fn sorting_preserves_locale_order_and_repeated_normalized_entries() -> Result<(), serde_json::Error> {
    let entries = serde_json::json!([[
        {"path": "/a/../z", "access": "write"},
        {"path": "/x/f", "access": "read"},
        {"path": "/z", "access": "deny"},
        {"path": "/ä", "access": "read"},
        {"path": "/", "access": "deny"}
    ]]);
    // Reverse the host's alphabetic order to make callback ordering observable.
    let mut failure = None;
    let compare = |pair: &str| match serde_json::from_str::<(String, String)>(pair) {
        Ok((left, right)) => right.cmp(&left),
        Err(error) => {
            failure = Some(error);
            std::cmp::Ordering::Equal
        }
    };
    let result = sandbox::parse_json(&sandbox::call(
        "orderEntries",
        &sandbox::transport_json(&entries),
        compare,
    ))?;
    if let Some(error) = failure {
        return Err(error);
    }
    assert_eq!(
        result.get("value"),
        Some(&serde_json::json!([
            {"path": "/", "access": "deny"},
            {"path": "/ä", "access": "read"},
            {"path": "/z", "access": "write"},
            {"path": "/z", "access": "deny"},
            {"path": "/x/f", "access": "read"}
        ]))
    );
    Ok(())
}
