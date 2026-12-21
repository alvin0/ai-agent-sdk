use ai_agent_sdk::{
    TokioHost,
    core::{io::AbortController, node},
};
use serde_json::{Value, json};
use std::{error::Error, path::MAIN_SEPARATOR};

fn fixture() -> serde_json::Result<Value> {
    serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/instructions-node/render.json"
    ))
}

fn policy(operation: &str, input: &Value) -> Result<Value, Box<dyn Error>> {
    node::policy(operation, input, &mut |_, _| Ok(Value::Null)).map_err(|error| error.to_string().into())
}

#[tokio::test]
async fn instruction_recording_replays_through_tokio_host() -> Result<(), Box<dyn Error>> {
    let recording = fixture()?;
    let root = std::env::temp_dir().join(format!("sdk-instructions-{}", std::process::id()));
    tokio::fs::create_dir_all(root.join("src")).await?;
    tokio::fs::create_dir_all(root.join(".git")).await?;
    let result = replay(&recording, &root).await;
    tokio::fs::remove_dir_all(root).await?;
    result
}

async fn replay(recording: &Value, root: &std::path::Path) -> Result<(), Box<dyn Error>> {
    let config = policy(
        "instructions.options",
        &json!({
            "options": { "fileNames": ["AGENTS.md", "copy.md"], "perDirectory": "all",
                "intro": field(field(recording, "options"), "intro"),
                "maxBytes": field(field(recording, "options"), "maxBytes") },
            "cwd": root,
        }),
    )?;
    for file in field(recording, "files").as_array().into_iter().flatten() {
        let path = root.join(field(file, "displayPath").as_str().ok_or("missing fixture path")?);
        tokio::fs::write(path, field(file, "content").as_str().ok_or("missing fixture content")?).await?;
    }
    let paths = field(recording, "touches")
        .as_array()
        .into_iter()
        .flatten()
        .map(|touch| policy("instructions.touch", touch))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(&json!(paths), field(recording, "paths"));
    let host = TokioHost::new()?;
    let actual = node::run(
        &host,
        "instructions.resolve",
        json!({
            "config": config, "dirs": [root.join("src")], "sep": MAIN_SEPARATOR.to_string(),
        }),
        &AbortController::new().signal(),
    )
    .await
    .map_err(|error| error.to_string())?;
    assert_eq!(
        field(field(&actual, "state"), "text"),
        field(field(recording, "rendered"), "text")
    );
    assert_eq!(
        field(field(&actual, "state"), "revision"),
        field(field(recording, "rendered"), "revision")
    );
    assert_eq!(field(&actual, "loaded"), &json!([root.join("AGENTS.md")]));
    Ok(())
}

fn field<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}
