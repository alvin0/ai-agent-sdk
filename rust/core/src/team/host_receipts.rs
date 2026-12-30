//! Consume one wave of live matcher facts. Only the host can test JS regular
//! expressions. The selected callbacks, their scopes and their receipts stay
//! in registration order even when their promises finish out of order.
use crate::io::bridge::policy::{Effect, Fault};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Launch {
    handlers: Vec<Row>,
    foreground_aborted: bool,
    has_background: bool,
    #[serde(default)]
    await_foreground_teardown: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    id: u32,
    background: bool,
    match_regex: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Channel {
    Unmatched,
    Foreground,
    Background,
}

pub(crate) fn select(matched: bool, background: bool) -> Channel {
    match (matched, background) {
        (false, _) => Channel::Unmatched,
        (true, false) => Channel::Foreground,
        (true, true) => Channel::Background,
    }
}

pub(crate) fn launch(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let wave = Launch::deserialize(input).map_err(|_| Fault::new("TypeError", "Invalid lifecycle wave"))?;
    let regexes = wave
        .handlers
        .iter()
        .filter(|row| row.match_regex)
        .map(|row| row.id)
        .collect::<Vec<_>>();
    let mut matches = if regexes.is_empty() {
        Vec::new()
    } else {
        let values = host("matches", json!(regexes))?;
        Vec::<bool>::deserialize(values).map_err(|_| Fault::new("Error", "Invalid matcher receipt"))?
    }
    .into_iter();
    let mut unmatched = Vec::new();
    let mut background = Vec::new();
    let mut selected = Vec::new();
    for (index, row) in wave.handlers.into_iter().enumerate() {
        let matched = !row.match_regex
            || matches
                .next()
                .ok_or_else(|| Fault::new("Error", "Missing matcher receipt"))?;
        match select(matched, row.background) {
            Channel::Unmatched => {
                unmatched.push(row.id);
                continue;
            }
            Channel::Background => background.push(row.id),
            Channel::Foreground => {}
        }
        let detached = row.background && !wave.foreground_aborted && wave.has_background;
        selected.push(json!({
            "index":index,
            "parent": if detached { "background" } else { "foreground" },
            "race": if !row.background && wave.await_foreground_teardown { "timeout" } else { "signal" },
            "channel": if row.background { "background" } else { "foreground" },
        }));
    }
    if matches.next().is_some() {
        return Err(Fault::new("Error", "Unexpected matcher receipt"));
    }
    Ok(json!({"selected":selected,"unmatched":unmatched,"background":background}))
}

/// A background registration cannot put a foreground tool onto the review path.
#[cfg(feature = "js-glue")]
pub(crate) fn foreground_match<E>(background: bool, matches: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
    Ok(select(true, background) == Channel::Foreground && matches()?)
}

#[cfg(test)]
mod tests {
    use super::{Fault, json, launch};

    #[test]
    fn select_in_registration_order_and_choose_scope_from_wave_facts() -> Result<(), Fault> {
        let wave = json!({
            "handlers":[
                {"id":1,"background":false,"matchRegex":true},
                {"id":4,"background":false,"matchRegex":false},
                {"id":5,"background":true,"matchRegex":true}
            ],
            "foregroundAborted":true,"hasBackground":true,"awaitForegroundTeardown":true
        });
        let reply = launch(&wave, &mut |kind, ids| {
            assert_eq!(kind, "matches");
            assert_eq!(ids, json!([1, 5]));
            Ok(json!([false, true]))
        })?;
        assert_eq!(
            reply,
            json!({
                "unmatched":[1],"background":[5],"selected":[
                    {"index":1,"channel":"foreground","parent":"foreground","race":"timeout"},
                    {"index":2,"channel":"background","parent":"foreground","race":"signal"}
                ]
            })
        );
        Ok(())
    }
}
