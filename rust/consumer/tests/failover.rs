//! Scenario 9. The four traces were recorded with withFailover on TypeScript 0.1.19.
use ai_agent_sdk::{Agent, Chunk, Error, Event, Finish, ModelRequest, Runtime};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::mpsc;

type Test = Result<(), Box<dyn std::error::Error>>;

fn chunks(case: &str, primary: bool) -> Vec<Result<Chunk, Error>> {
    if primary && case != "visible" {
        let code = if case == "invalid" {
            "INVALID_REQUEST"
        } else {
            "TRANSPORT"
        };
        return vec![Err(Error::model(code, "rejected"))];
    }
    let text = if primary { "partial" } else { "ok" };
    let last = if primary {
        Err(Error::model("TRANSPORT", "interrupted"))
    } else {
        Ok(Chunk::Finish(Finish::Stop))
    };
    vec![
        Ok(Chunk::text_start(0)),
        Ok(Chunk::delta(0, text)),
        Ok(Chunk::text_end(0, text)),
        Ok(Chunk::usage(3, 2)),
        last,
    ]
}

async fn observe(runtime: &Runtime) -> Result<Value, Error> {
    let agent = Agent::builder("helper")
        .model("pool", "auto")
        .instructions("Help")
        .build()?;
    let mut session = runtime.session(&agent).open()?;
    let mut reader = session.stream("hello");
    let mut visible = String::new();
    while let Some(Ok(event)) = reader.next().await {
        if let Event::TextDelta { text, .. } = event {
            visible.push_str(&text);
        }
    }
    let result = reader.finish().await;
    let report = session.last_report().ok_or_else(|| Error::host("missing report"))?;
    let tokens = report.usage.total_tokens.unwrap_or_default();
    Ok(match result {
        Ok(_) => json!({ "visible":visible, "tokens":tokens }),
        Err(Error::Model { code, .. }) => json!({ "visible":visible, "tokens":tokens, "error":code }),
        Err(error) => return Err(error),
    })
}

async fn compare(case: &'static str) -> Test {
    let (tx, rx) = mpsc::channel();
    let adapter = |primary| {
        let log = tx.clone();
        move |input: ModelRequest| {
            assert!(log.send(format!("{}/{}", input.provider, input.model)).is_ok());
            stream::iter(chunks(case, primary))
        }
    };
    let runtime = Runtime::builder()
        .model_provider("first", adapter(true))
        .model_provider("spare", adapter(false))
        .failover("pool", [("first", "a"), ("spare", "b")])
        .build()?;
    let mut runs = vec![observe(&runtime).await?];
    if case == "cooldown" {
        runs.push(observe(&runtime).await?);
    }
    let tokens: u64 = runs.iter().filter_map(|run| run.get("tokens")?.as_u64()).sum();
    if case == "invalid" {
        assert_eq!(tokens, 0); // The TypeScript parity fixture uses totalTokens ?? 0.
        assert_eq!(runtime.usage().tokens, ai_agent_sdk::Usage::default());
        assert_eq!(runtime.usage().incomplete_runs, 1);
    } else {
        assert_eq!(runtime.usage().tokens.total_tokens, Some(tokens));
    }
    let actual = json!({ "requests":rx.try_iter().collect::<Vec<_>>(), "runs":runs });
    let fixture: Value = serde_json::from_slice(include_bytes!("parity.json"))?;
    assert_eq!(
        fixture.get("failover").and_then(|v| v.get(case)),
        Some(&actual),
        "{case}"
    );
    Ok(())
}

#[tokio::test]
async fn precommit_transport_failure() -> Test {
    compare("transport").await
}

#[tokio::test]
async fn invalid_request_stops_at_primary() -> Test {
    compare("invalid").await
}

#[tokio::test]
async fn visible_output_prevents_a_second_charge() -> Test {
    compare("visible").await
}

#[tokio::test]
async fn second_session_skips_the_cooling_model() -> Test {
    compare("cooldown").await
}
