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
