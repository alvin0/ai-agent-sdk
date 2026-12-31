use super::*;
use serde_json::json;

fn open(config: Value) -> Result<Box<Board>> {
    parse::<Config>(&config.to_string())?.open("team1")
}
fn local() -> Result<Box<Board>> {
    open(json!({"channels":[{"name":"dev"},{"name":"secret","read":["/root"]}]}))
}
fn durable(requirement: &str) -> Result<Box<Board>> {
    open(json!({"channels":[{"name":"dev"}],"binding":{"bindingId":"board",
        "store":{"kind":"memory-store","apiVersion":1,"load":"function","commit":"function"},
        "scope":{"kind":"team","namespace":"tenant"},"requirement":requirement}}))
}
fn run(b: &mut Board, who: &str, tool: Tool, body: Value) -> Result<Reply> {
    b.tool(who, BoardQuery::tool(tool, &body.to_string())?, "2026-12-18T00:00:00Z")
}
fn message(key: &str) -> Value {
    json!({"request_id":key,"text":"result","channel":"dev"})
}
fn recipients(r: Reply) -> Result<Vec<String>> {
    Ok(r.notice.ok_or("missing notice")?.recipients.into_iter().collect())
}
#[test]
fn thread_watchers_and_opt_out_are_independent() -> Result<()> {
    let mut b = local()?;
    run(
        &mut b,
        "/root/a",
        Tool::BoardSubscribe,
        json!({"channel":"dev","subscribed":true,"request_id":"s"}),
    )?;
    let root = run(&mut b, "/root", Tool::BoardPost, message("a"))?;
    assert_eq!(recipients(root)?, ["/root/a"]);
    let reply = json!({"channel":"dev","request_id":"a","thread_id":"p1","text":"reply"});
    assert_eq!(
        recipients(run(&mut b, "/root/b", Tool::BoardPost, reply.clone())?)?,
        ["/root"]
    );
    assert!(run(&mut b, "/root/b", Tool::BoardPost, reply.clone())?.notice.is_none());
    assert!(run(&mut b, "/root/b", Tool::BoardAppend, reply).is_err());
    run(
        &mut b,
        "/root",
        Tool::BoardSubscribe,
        json!({"channel":"dev","thread_id":"p1","subscribed":false,"request_id":"b"}),
    )?;
    let muted =
        json!({"channel":"dev","request_id":"c","thread_id":"p1","text":"reply","mentions":["/root","/root/b"]});
    assert_eq!(
        recipients(run(&mut b, "/root/a", Tool::BoardPost, muted)?)?,
        ["/root/b"]
    );
    assert!(
        run(
            &mut b,
            "/root/a",
            Tool::BoardPost,
            json!({"channel":"dev","request_id":"x","thread_id":"p2","text":"bad"})
        )
        .is_err()
    );
    let silent = run(&mut b, "/root", Tool::BoardAppend, message("silent"))?;
    assert!(silent.notice.is_none());
    assert!(
        recipients(run(
            &mut b,
            "/root/b",
            Tool::BoardPost,
            json!({"channel":"dev","thread_id":"p4","request_id":"x","text":"r"})
        )?)?
        .is_empty()
    );
    Ok(())
}
#[test]
fn access_applies_to_read_reply_mention_and_retry() -> Result<()> {
    let mut b =
        open(json!({"channels":[{"name":"dev","read":["/root","/root/a"],"post":["/root"],"reply":["/root/a"]}]}))?;
    let post = json!({"request_id":"x","channel":"dev","text":"private","mentions":["/root/b","/root/a"]});
    assert!(run(&mut b, "/root/a", Tool::BoardAppend, post.clone()).is_err());
    assert_eq!(recipients(run(&mut b, "/root", Tool::BoardPost, post)?)?, ["/root/a"]);
    let reply = json!({"request_id":"y","channel":"dev","thread_id":"p1","text":"hi"});
    assert!(run(&mut b, "/root", Tool::BoardPost, reply.clone()).is_err());
    run(&mut b, "/root/a", Tool::BoardPost, reply)?;
    assert!(run(&mut b, "/root/b", Tool::BoardRead, json!({"post_id":"p1"})).is_err());
    assert!(run(&mut b, "/root/b", Tool::BoardList, json!({"channel":"dev"})).is_err());
    assert_eq!(
        json!(run(&mut b, "/root/b", Tool::BoardChannels, json!({}))?.value),
        json!({"channels":[]})
    );
    assert!(open(json!({"channels":[{"name":"dev","post":null}]})).is_err());
    Ok(())
}
#[test]
fn escaped_pages_round_trip_and_enforce_caps() -> Result<()> {
    let mut b = local()?;
    for (i, text) in ["🍪".repeat(16384), "x".repeat(65536), "\n\\\"\u{0001}".repeat(16384)]
        .iter()
        .enumerate()
    {
        let write = json!({"channel":"dev","request_id":i.to_string(),"text":text});
        let receipt = run(&mut b, "/root", Tool::BoardPost, write)?;
        let value = json!(receipt.value);
        let id = value.get("post_id").ok_or("missing id")?;
        let mut result = String::new();
        let mut offset = 0;
        loop {
            let page = json!(run(&mut b, "/root", Tool::BoardRead, json!({"post_id":id,"offset":offset}))?.value);
            assert!(page.to_string().len() <= OUTPUT);
            let part = page.get("text").and_then(Value::as_str).ok_or("no page")?;
            assert!(part.chars().count() <= 20000);
            result.push_str(part);
            if let Some(next) = page.get("next_offset").and_then(Value::as_u64) {
                assert!(next > offset);
                offset = next;
            } else {
                break;
            }
        }
        assert_eq!(&result, text);
    }
    for bad in [
        json!({"channel":"dev","request_id":"x","text":"🍪".repeat(16385)}),
        json!({"channel":"dev","request_id":"x","text":"x","mentions":vec!["/root";9]}),
        json!({"channel":"dev","request_id":"x","text":"x","author":"/root/b"}),
    ] {
        assert!(run(&mut b, "/root", Tool::BoardPost, bad).is_err());
    }
    Ok(())
}
#[test]
fn publish_only_after_matching_cas_and_restore_silently() -> Result<()> {
    let mut b = durable("required")?;
    b.load()?;
    b.receipt(1, json!({"status":"not-found"}))?;
    let pending = run(&mut b, "/root", Tool::BoardPost, message("a"))?;
    assert!(pending.notice.is_none() && b.data.posts.is_empty());
    let packet = json!(pending.value);
    let snapshot = packet.pointer("/request/input/snapshot").ok_or("missing snapshot")?;
    assert!(b.receipt(3, json!({"status":"committed","revision":"stale"})).is_err());
    let accepted = b.receipt(2, json!({"status":"committed","revision":"r1"}))?;
    assert!(accepted.notice.is_some());
    let mut other = durable("required")?;
    other.load()?;
    assert!(
        other
            .receipt(1, json!({"status":"loaded","revision":"r1","snapshot":snapshot}))?
            .notice
            .is_none()
    );
    let retry = run(&mut other, "/root", Tool::BoardPost, message("a"))?;
    assert_eq!(json!(retry.value), json!(accepted.value));
    assert!(retry.notice.is_none());
    let write = run(&mut other, "/root/b", Tool::BoardPost, message("a"))?;
    assert_eq!(
        *json!(write.value)
            .pointer("/request/input/expectedRevision")
            .ok_or("revision")?,
        "r1"
    );
    assert!(other.receipt(2, json!({"status":"failed"})).is_err());
    assert_eq!(other.data.posts.len(), 1);
    Ok(())
}
#[test]
fn invalid_load_never_grants_permission_to_overwrite() -> Result<()> {
    for requirement in ["required", "best-effort"] {
        let mut b = durable(requirement)?;
        b.load()?;
        let outcome = b.receipt(
            1,
            json!({"status":"loaded","revision":"r","snapshot":{"version":1,"items":[{}]}}),
        );
        let write = run(&mut b, "/root", Tool::BoardPost, message("new"));
        assert_eq!(outcome.is_err(), requirement == "required");
        assert_eq!(write.is_err(), requirement == "required");
        if let Ok(ok) = write {
            assert!(json!(ok.value).get("request").is_none())
        }
    }
    Ok(())
}
