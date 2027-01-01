//! Public filesystem policy on discovery, activation and refresh.
mod login_home;
use ai_agent_sdk::skills::FileSystemSkills;
use serde_json::{Value, json};
use std::fs;

#[tokio::test]
async fn applies_and_reloads_the_policy() -> Result<(), Box<dyn std::error::Error>> {
    let root = login_home::Home::create()?;
    let directory = root.0.join("review");
    fs::create_dir_all(directory.join("agents"))?;
    let text = "---\nname: review\ndescription: Review a change.\n---\nUse the checklist.";
    fs::write(directory.join("SKILL.md"), text)?;
    let policy = directory.join("agents/openai.yaml");
    let provider = FileSystemSkills::new(&root.0, "project-agents")?;
    fs::write(&policy, "policy:\n  allow_implicit_invocation: false # explicit only\n")?;
    let listed = provider.list().await?;
    let item = listed.first().ok_or("missing review")?;
    let loaded = provider.load(item).await?.ok_or("missing definition")?;
    fs::write(&policy, "policy: { allow_implicit_invocation: true }\n")?;
    let refreshed = provider.list().await?;
    let updated = refreshed.first().ok_or("missing updated review")?;
    fs::write(&policy, "policy:\n  allow_implicit_invocation: \"false\"\n")?;
    let invalid = provider.list().await.err().ok_or("accepted a quoted boolean")?;
    assert!(invalid.to_string().contains("skill metadata"));
    let actual = json!({
        "discovered": item.invocation,
        "loaded": loaded.summary.invocation,
        "updated": updated.invocation,
    });
    let expected: Value = serde_json::from_str(include_str!("skill_file_policy.json"))?;
    assert_eq!(actual, expected);
    Ok(())
}

#[tokio::test]
async fn refuses_aliases_duplicates_depth_and_size_before_loading() -> Result<(), Box<dyn std::error::Error>> {
    let root = login_home::Home::create()?;
    let directory = root.0.join("review");
    fs::create_dir_all(directory.join("agents"))?;
    let text = "---\nname: review\ndescription: Review a change.\n---\nRead.";
    fs::write(directory.join("SKILL.md"), text)?;
    let policy = directory.join("agents/openai.yaml");
    let provider = FileSystemSkills::new(&root.0, "project-agents")?;
    let alias = "a: &flag true\npolicy: {allow_implicit_invocation: *flag}";
    let nested = format!("notes: {}1{}", "[".repeat(16), "]".repeat(16));
    let long = format!("notes: [{}]", "1,".repeat(4095));
    for (document, reason) in [
        (alias, "contains unsupported YAML aliases"),
        ("policy: {}\npolicy: {}\n", "is invalid YAML: "),
        (&nested, "exceeds YAML depth 16"),
        (&long, "exceeds 4096 YAML nodes"),
    ] {
        fs::write(&policy, document)?;
        let error = provider.list().await.err().ok_or("invalid metadata accepted")?;
        let prefix = format!("skill metadata '{}' {reason}", policy.display());
        assert!(error.to_string().starts_with(&prefix), "{error}");
    }
    Ok(())
}
