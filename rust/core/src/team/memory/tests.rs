use super::*;

fn open(config: Value) -> Result<Box<Memory>, String> {
    serde_json::from_value::<Config>(config)
        .map_err(|e| e.to_string())?
        .open("dev", "2026-12-17T00:00:00Z")
        .map_err(str::to_owned)
}
fn note(memory: &mut Memory, body: Value) -> Result<Value, String> {
    memory
        .note(&body.to_string(), "/root/worker", "2026-12-17T00:00:00Z")
        .map(|step| json!(step))
        .map_err(str::to_owned)
}
fn binding(requirement: &str) -> Value {
    json!({"binding":{"bindingId":"team",
        "store":{"kind":"memory-store","apiVersion":1,"load":"function","commit":"function"},
        "scope":{"kind":"team","namespace":"tenant"},"requirement":requirement}})
}
#[test]
fn priorities_and_code_unit_boundaries() -> Result<(), String> {
    for cap in 1..140 {
        let m = open(json!({"maxInjectedChars":cap,"seed":[
            {"kind":"progress","text":"unimportant"},
            {"kind":"decision","id":"b","text":"ship"},
            {"kind":"objective","id":"a","text":"🍪🥐"}
        ]}))?;
        let summary = m.summary.read()?.ok_or("missing")?;
        assert!(units(&summary) <= cap);
        assert!(
            "[objective /root a] 🍪🥐\n[decision /root b] ship\n[progress /root note:1] unimportant\n"
                .starts_with(&summary)
        );
    }
    Ok(())
}

#[test]
fn capacity_updates_and_append_only_notes() -> Result<(), String> {
    let mut m = open(json!({"maxItems":2,"maxStoredChars":7,"maxItemChars":5}))?;
    note(&mut m, json!({"kind":"fact","text":"abc"}))?;
    note(&mut m, json!({"kind":"fact","text":"xyz","id":"stable"}))?;
    for body in [
        json!({"kind":"fact","text":"bad","id":"note:1"}),
        json!({"kind":"fact","text":"extra"}),
        json!({"kind":"fact","text":"12345","id":"stable"}),
        json!({"kind":"fact","text":"evil","id":"stable","author":"/root"}),
    ] {
        assert!(note(&mut m, body).is_err());
    }
    note(&mut m, json!({"kind":"decision","text":"okay","id":"stable"}))?;
    let result = m.read(r#"{"query":"KaY","kinds":["decision"],"limit":1}"#)?;
    assert_eq!(
        *result.pointer("/items/0/author").ok_or("missing field")?,
        "/root/worker"
    );
    assert_eq!(*result.pointer("/items/0/id").ok_or("missing field")?, "stable");
    assert_eq!(m.rows.len(), 2);
    assert!(m.read(r#"{"limit":0}"#).is_err());
    Ok(())
}
#[test]
fn read_bound_includes_json_escaping() -> Result<(), String> {
    for text in ["\n\t\"x", "🦀", "x"] {
        let mut m = open(json!({}))?;
        note(&mut m, json!({"kind":"fact","text":text.repeat(16000)}))?;
        let page = m.read("{}")?;
        assert!(page.to_string().len() <= 12288);
        assert_eq!(*page.pointer("/truncated").ok_or("missing field")?, true);
    }
    Ok(())
}
#[test]
fn revision_and_visibility_follow_matching_receipt() -> Result<(), String> {
    let mut m = open(binding("required"))?;
    let load = json!(m.load()?);
    assert_eq!(
        *load.pointer("/request/key").ok_or("missing field")?,
        r#"["ai-agent-sdk-team-memory",1,"tenant","dev"]"#
    );
    assert!(m.settle(2, json!({"status":"not-found"})).is_err());
    m.settle(1, json!({"status":"not-found"}))?;
    let pending = note(&mut m, json!({"kind":"fact","text":"alpha"}))?;
    assert_eq!(
        *pending
            .pointer("/request/input/expectedRevision")
            .ok_or("missing field")?,
        Value::Null
    );
    assert!(m.rows.is_empty());
    m.settle(2, json!({"status":"committed","revision":"a"}))?;
    assert_eq!(m.rows.len(), 1);
    let mut reloaded = open(binding("required"))?;
    reloaded.load()?;
    reloaded.settle(
        1,
        json!({"status":"loaded","revision":"a",
            "snapshot":*pending.pointer("/request/input/snapshot").ok_or("missing field")?}),
    )?;
    assert_eq!(m.snapshot(), reloaded.snapshot());
    let next = note(&mut reloaded, json!({"kind":"fact","text":"beta"}))?;
    assert_eq!(
        *next.pointer("/request/input/expectedRevision").ok_or("missing field")?,
        "a"
    );
    assert!(reloaded.settle(2, json!({"status":"failed"})).is_err());
    assert_eq!(reloaded.snapshot(), m.snapshot());
    assert!(reloaded.load().is_err());
    Ok(())
}
#[test]
fn invalid_load_never_grants_create() -> Result<(), String> {
    for required in [true, false] {
        let mut m = open(binding(if required { "required" } else { "best-effort" }))?;
        m.load()?;
        assert_eq!(
            m.settle(1, json!({"status":"loaded","revision":"x","snapshot":{"wrong":true}}))
                .is_err(),
            required
        );
        let write = note(&mut m, json!({"kind":"fact","text":"local"}));
        assert_eq!(write.is_err(), required);
        if let Ok(value) = write {
            assert!(value.get("request").is_none());
        }
    }
    Ok(())
}

#[test]
fn concurrent_members_require_the_prior_ticket_to_settle() -> Result<(), String> {
    let mut m = open(binding("required"))?;
    m.load()?;
    m.settle(1, json!({"status":"not-found"}))?;
    let write = r#"{"kind":"fact","text":"observed"}"#;
    m.note(write, "/root/a", "2026-12-18T00:00:00Z")?;
    assert!(m.note(write, "/root/b", "2026-12-18T00:00:01Z").is_err());
    assert!(m.rows.is_empty());
    m.settle(2, json!({"status":"committed","revision":"r1"}))?;
    let next = json!(m.note(write, "/root/b", "2026-12-18T00:00:01Z")?);
    assert_eq!(
        *next.pointer("/request/input/expectedRevision").ok_or("revision")?,
        "r1"
    );
    assert!(m.settle(2, json!({"status":"committed","revision":"stale"})).is_err());
    assert!(m.settle(3, json!({"status":"failed"})).is_err());
    assert_eq!(m.rows.len(), 1);
    assert_eq!(m.rows.first().ok_or("missing")?.author, "/root/a");
    Ok(())
}
