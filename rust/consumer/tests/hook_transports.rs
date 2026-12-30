//! Command and HTTP handlers operate independently of a JavaScript runtime.
mod provider_peer;
use ai_agent_sdk::{
    Agent, Chunk, CommandHook, Error, Finish, HookEvent, HookInput, HookOutput, HttpHook, ModelRequest,
    load_hooks_settings,
};
use serde_json::{Value, json};
use std::{
    env,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::TcpListener, time::timeout};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn reference(name: &str) -> Test<Value> {
    let row: Value = serde_json::from_str(include_str!("hook_transports.json"))?;
    Ok(row.get(name).ok_or("row")?.clone())
}

fn mapped(value: Result<HookOutput, Error>) -> Value {
    match value {
        Err(error) => json!({"error":error.to_string()}),
        Ok(reply) => {
            if let Some(text) = reply.message() {
                return json!({"systemMessage":text});
            }
            if let Some(context) = reply.context() {
                return json!({"additionalContext":context});
            }
            Value::Null
        }
    }
}

#[tokio::test]
async fn http_hooks_limit_output_and_validate_the_wire() -> Test {
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/hook", server.local_addr()?);
    let peer = tokio::spawn(serve(server));
    let mut results = Vec::new();
    for limit in [100, 100, 100, 100, 4] {
        let hook = HttpHook::new(&url)?
            .header("X-Test", "val$IGNORED")
            .header("Content-Type", "text/plain")
            .max_output_bytes(limit);
        results.push(mapped(hook.run(HookInput::session_start("startup")).await));
    }
    let log = timeout(Duration::from_secs(5), peer).await???;
    assert_eq!(json!({"results":results,"log":log}), reference("http")?);
    Ok(())
}

async fn serve(server: TcpListener) -> std::io::Result<Vec<Value>> {
    let mut log = Vec::new();
    for reply in [r#"{"systemMessage":"ready"}"#, "not JSON", "", "error", "abcdef"] {
        let (mut socket, _) = server.accept().await?;
        let request = provider_peer::request(&mut socket).await?;
        assert_eq!(request.path, "/hook");
        let body = request.body;
        log.push(json!([
            "POST",
            body.get("source"),
            body.get("hook_event_name"),
            body.get("cwd") == Some(&json!(env::current_dir()?)),
            request.headers.get("x-test"),
            request.headers.get("content-type")
        ]));
        let status = if reply == "error" { 503 } else { 200 };
        provider_peer::reply(socket, status, reply).await?;
    }
    Ok(log)
}

#[cfg(unix)]
fn script(text: &str) -> CommandHook {
    CommandHook::new("/bin/sh").args(["-c", text])
}

#[cfg(unix)]
async fn capture(hook: CommandHook) -> Value {
    mapped(hook.run(HookInput::session_start("startup")).await)
}

#[cfg(unix)]
#[tokio::test]
async fn command_hooks_map_status_drain_pipes_and_stop_at_the_deadline() -> Test {
    let log = Arc::new(Mutex::new(Vec::new()));
    let events = log.clone();
    let context = capture(script(
        r#"IFS= read -r row; case "$row" in *startup*) echo startup;; *) exit 1;; esac"#,
    ))
    .await;
    let message = capture(
        script(r#"echo '{"systemMessage":"ready","unknown":1}'"#).on_diagnostic(move |d| {
            if let Ok(mut values) = events.lock() {
                values.push(json!({"event":d.event,"key":d.key,"message":d.message}));
            }
        }),
    )
    .await;
    let failure = capture(script("echo failed >&2; exit 7")).await;
    let overflow = capture(script("echo abcdef").max_output_bytes(4)).await;
    let blocked = capture(script("echo stop >&2; exit 2")).await;
    let timer = capture(script("exec /bin/sleep 3").timeout(Duration::from_millis(50))).await;
    let actual = json!({"context":context,"message":message,"failure":failure,"overflow":overflow,
        "blocked":blocked,"timeout":timer,"log":*log.lock().map_err(|_|"diagnostics")?});
    assert_eq!(actual, reference("commands")?);
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn settings_are_explicit_and_attach_to_sessions() -> Test {
    let dir = env::current_dir()?;
    let path = dir.join(format!("settings-{}.json", std::process::id()));
    let spec = json!({"type":"command","command":"/bin/sh","args":["-c","echo loaded"]});
    let hooks = json!({"SessionStart":[{"matcher":"startup","hooks":[spec,spec,{"type":"unknown"}]}]});
    std::fs::write(&path, format!("\u{feff}{}", json!({"hooks":hooks})))?;
    let loaded = load_hooks_settings(&dir, [&path]);
    std::fs::remove_file(path)?;
    let settings = loaded?;
    let log = settings.diagnostics().iter().map(|d| &d.message).collect::<Vec<_>>();
    let mut rows = Vec::new();
    for item in settings.entries() {
        assert_eq!(item.event(), HookEvent::SessionStart);
        let output = item.run(HookInput::session_start("startup")).await;
        rows.push(json!([item.matcher(), mapped(output)]));
    }
    assert_eq!(json!({"log":log,"rows":rows}), reference("settings")?);
    let agent = Agent::builder("a").instructions("hello").model("p", "test").build()?;
    let mut session = agent
        .session()
        .hook_settings(settings)
        .model_provider("p", |input: ModelRequest| {
            let included = input
                .messages
                .iter()
                .flat_map(|m| m.content.iter())
                .filter_map(|block| block.fields.get("text").and_then(Value::as_str))
                .any(|text| text.contains("loaded"));
            let reply = if included || input.system.contains("loaded") {
                "included"
            } else {
                "absent"
            };
            futures_util::stream::iter([Ok(Chunk::text_end(0, reply)), Ok(Chunk::Finish(Finish::Stop))])
        })
        .open()?;
    assert_eq!(session.run("work").await?.text, "included");
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn startup_events_follow_explicit_file_order_and_skip_duplicates() -> Test {
    let dir = env::current_dir()?;
    let mut files = Vec::new();
    for label in ["zeta", "alpha"] {
        let file = dir.join(format!("order-{label}-{}.json", std::process::id()));
        let message = json!({"systemMessage":label});
        let command = json!({"type":"command","command":"/bin/echo","args":[message.to_string()]});
        let settings = json!({"hooks":{"SessionStart":[{"hooks":[command]}]}});
        std::fs::write(&file, settings.to_string())?;
        files.push(file);
    }
    let loaded = load_hooks_settings(&dir, files.iter().chain(&files));
    for file in files {
        std::fs::remove_file(file)?;
    }
    let mut session = Agent::builder("test")
        .model("p", "test")
        .instructions("x")
        .build()?
        .session()
        .hook_settings(loaded?)
        .model_provider("p", |_: ModelRequest| {
            futures_util::stream::iter([Ok(Chunk::text_end(0, "ok")), Ok(Chunk::Finish(Finish::Stop))])
        })
        .open()?;
    let mut run = session.stream("work");
    let mut messages = Vec::new();
    while let Some(event) = run.next().await {
        if let ai_agent_sdk::Event::HookSystemMessage(text) = event? {
            messages.push(text);
        }
    }
    run.finish().await?;
    assert_eq!(messages, ["zeta", "alpha"]);
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn unix_signal_names_process_groups_and_settings_match_typescript() -> Test {
    let mut reference: Value = serde_json::from_str(include_str!("hook_unix.json"))?;
    reference.as_object_mut().ok_or("fixture")?.remove("background");
    let dir = env::temp_dir().join(format!("hook-termination-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let killed = capture(script("kill -KILL $$")).await;
    let terminated = capture(script("kill -TERM $$")).await;
    let timer = capture(
        script("(: > ready && /bin/sleep 0.6 && : > leaked) & wait")
            .project_dir(&dir)
            .timeout(Duration::from_millis(250)),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(750)).await;
    let started = dir.join("ready").exists();
    let leaked = dir.join("leaked").exists();
    let settings = matcher_settings(&dir);
    std::fs::remove_dir_all(&dir)?;
    assert!(started);
    assert_eq!(killed.get("error"), reference.get("killed"));
    assert_eq!(terminated.get("error"), reference.get("terminated"));
    let actual = json!({
        "killed": killed.get("error"), "terminated":terminated.get("error"),
        "timeout":timer.get("error"),"leaked":leaked,"settings":settings?,
    });
    assert_eq!(actual, reference);
    Ok(())
}

#[cfg(unix)]
fn matcher_settings(dir: &std::path::Path) -> Test<Value> {
    let mut specs = Vec::new();
    for pattern in [
        "^start(up)?$",
        "^start(up)?$",
        "^[a-z]+$",
        "replaced!",
        "resume|startup",
    ] {
        let command = json!({"type":"command","command":"/bin/sh","args":["-c","echo ok"],
            "async":pattern.starts_with("^start")});
        specs.push(json!({"matcher":pattern,"hooks":[command]}));
    }
    let mut data = serde_json::to_vec(&json!({"hooks":{"SessionStart":specs}}))?;
    *data.iter_mut().find(|byte| **byte == b'!').ok_or("fixture")? = 255;
    std::fs::write(dir.join("hooks.json"), data)?;
    let loaded = load_hooks_settings(dir, ["hooks.json"])?;
    let matchers = loaded.entries().iter().map(|row| row.matcher()).collect::<Vec<_>>();
    let diagnostics = loaded.diagnostics().iter().map(|row| &row.message).collect::<Vec<_>>();
    let background = loaded
        .entries()
        .iter()
        .map(|row| row.is_background())
        .collect::<Vec<_>>();
    Ok(json!({"diagnostics":diagnostics,"matchers":matchers,"background":background}))
}

async fn read_turn(session: &mut ai_agent_sdk::Session, messages: &mut Vec<String>) -> Test<String> {
    let mut run = session.stream("hi");
    while let Some(event) = run.next().await {
        if let ai_agent_sdk::Event::HookSystemMessage(message) = event? {
            messages.push(message);
        }
    }
    Ok(run.finish().await?.text)
}

async fn deferred(
    input: HookInput,
    gate: Arc<tokio::sync::Notify>,
    log: Arc<Mutex<Vec<&'static str>>>,
) -> Result<HookOutput, Error> {
    log.lock().map_err(|_| Error::host("log"))?.push("start");
    gate.notified().await;
    let state = if input.cancel.reason().is_some() {
        "aborted"
    } else {
        "answer"
    };
    log.lock().map_err(|_| Error::host("log"))?.push(state);
    Ok(HookOutput::default()
        .system_message("notice")
        .additional_context("carried")
        .stop("ignored"))
}

#[tokio::test]
async fn matched_background_answer_arrives_once_and_cannot_stop_a_run() -> Test {
    use ai_agent_sdk::Hook;
    use tokio::sync::Notify;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let context = Arc::new(Mutex::new(Vec::new()));
    let release = Arc::new(Notify::new());
    let gate = release.clone();
    let observed = calls.clone();
    let captured = context.clone();
    let missed = calls.clone();
    let startup = Hook::new(HookEvent::SessionStart);
    let mut session = Agent::builder("a")
        .model("p", "test")
        .build()?
        .session()
        .lifecycle_hook(startup.clone().regex("^resume$"), move |_| {
            let log = missed.clone();
            async move {
                log.lock().map_err(|_| Error::host("log"))?.push("miss");
                Ok(HookOutput::default())
            }
        })
        .lifecycle_hook(startup.regex("^start(up)?$").background(true), move |input| {
            deferred(input, gate.clone(), observed.clone())
        })
        .model_provider("p", move |request: ModelRequest| {
            if let Ok(mut rows) = captured.lock() {
                rows.push(
                    request.system.contains("carried")
                        || serde_json::to_string(&request.messages).is_ok_and(|text| text.contains("carried")),
                );
            }
            ai_agent_sdk::model_stream([
                Chunk::text_end(0, "ok"),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::Stop),
            ])
        })
        .open()?;
    let mut messages = Vec::new();
    let mut text = vec![timeout(Duration::from_secs(3), read_turn(&mut session, &mut messages)).await??];
    calls.lock().map_err(|_| "log")?.push("first");
    release.notify_one();
    tokio::task::yield_now().await;
    text.push(read_turn(&mut session, &mut messages).await?);
    let data: Value = serde_json::from_str(include_str!("hook_unix.json"))?;
    let result = json!({"calls":*calls.lock().map_err(|_|"log")?, "messages":messages,"text":text,
        "context":*context.lock().map_err(|_|"log")?});
    assert_eq!(&result, data.get("background").ok_or("missing")?);
    Ok(())
}

#[tokio::test]
async fn background_callback_scope_ends_when_session_is_dropped() -> Test {
    use ai_agent_sdk::Hook;
    let (signal, mut receive) = tokio::sync::mpsc::unbounded_channel();
    let mut session = Agent::builder("a")
        .model("p", "test")
        .build()?
        .session()
        .model_provider("p", |_: ModelRequest| {
            ai_agent_sdk::model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
        })
        .lifecycle_hook(Hook::new(HookEvent::Stop).background(true), move |input| {
            let sent = signal.send(input.cancel);
            async move {
                sent.map_err(|_| Error::host("missing test receiver"))?;
                std::future::pending().await
            }
        })
        .open()?;
    assert_eq!(timeout(Duration::from_secs(3), session.run("hi")).await??.text, "ok");
    let live = receive.try_recv()?;
    assert!(live.reason().is_none());
    drop(session);
    timeout(Duration::from_secs(3), live.cancelled()).await?;
    Ok(())
}

#[cfg(unix)]
#[test]
fn configured_background_handlers_keep_their_matcher_and_channel() -> Test {
    let dir = env::temp_dir().join(format!("hook-settings-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let data = json!({"hooks":{"SessionStart":[{
        "matcher":"^start", "hooks":[
            {"type":"command","command":"/bin/echo","async":true},
            {"type":"command","command":"/bin/echo","async":false}
        ]
    }]}});
    std::fs::write(dir.join("hooks.json"), serde_json::to_vec(&data)?)?;
    let loaded = load_hooks_settings(&dir, ["hooks.json"]);
    std::fs::remove_dir_all(&dir)?;
    let loaded = loaded?;
    let entries = loaded
        .entries()
        .iter()
        .map(|row| (row.matcher(), row.is_background()))
        .collect::<Vec<_>>();
    assert_eq!(entries, [("/^start/", true), ("/^start/", false)]);
    Ok(())
}
