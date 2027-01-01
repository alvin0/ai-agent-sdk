//! Ordered project discovery, host I/O observations and plugin revision checks.
mod login_home;

use ai_agent_sdk::skills::FileSystemSkills;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn create(root: &Path, id: &str) -> Test<PathBuf> {
    let dir = root.join("skills").join(id);
    fs::create_dir_all(&dir)?;
    let path = dir.join("SKILL.md");
    fs::write(&path, format!("---\nname: {id}\ndescription: Guide.\n---\nRead me."))?;
    fs::write(dir.join("guide.md"), "details")?;
    Ok(path)
}

#[tokio::test]
async fn reject_invalid_candidate_source() -> Test {
    let root = login_home::Home::create()?;
    create(&root.0, "review")?;
    let files = FileSystemSkills::new(root.0.join("skills"), " ")?;
    let error = files.list().await.err().ok_or("accepted blank source")?;
    assert!(error.to_string().contains("source"), "{error}");
    Ok(())
}

#[tokio::test]
async fn project_discovery_telemetry_and_saved_plugin_references() -> Test {
    let root = login_home::Home::create()?;
    let cwd = root.0.join("app");
    fs::create_dir(root.0.join(".git"))?;
    fs::create_dir(&cwd)?;
    let path = create(&root.0.join(".agents"), "review")?;
    create(&cwd.join(".dsh"), "local")?;
    let events = Arc::new(Mutex::new(Vec::new()));
    let log = events.clone();
    let files = FileSystemSkills::project(&cwd)?.id("desk").include_project_dsh(true);
    let observed = files.clone().on_io(move |e| {
        log.lock().unwrap_or_else(|err| err.into_inner()).push(json!([
            e.phase,
            e.operation,
            e.skill_id,
            e.bytes_read,
            e.entries_scanned
        ]));
    });
    let rows = observed.discover().await?;
    let summaries: Vec<_> = rows
        .iter()
        .map(|s| json!([s.summary.id, s.summary.source, s.summary.provider]))
        .collect();
    let plugin = files.plugin();
    let catalog = plugin.list().await?;
    let reference = catalog.candidates.first().ok_or("no review")?.reference();
    let loaded = plugin.load(reference).await?.ok_or("no definition")?;
    let resource = plugin.read_resource(reference, "guide.md").await?;
    fs::write(path, "---\nname: review\ndescription: Updated guide.\n---\nEdited.")?;
    let changed = plugin.list().await?;
    let stale = plugin.load(reference).await?.is_none();
    let actual = json!({
        "rows":summaries, "resource":resource, "instructions":loaded.instructions,
        "stale":stale, "revisionChanged":catalog.revision != changed.revision,
        "events":*events.lock().unwrap_or_else(|e| e.into_inner())
    });
    let expected: Value = serde_json::from_str(include_str!("skill_file_project.json"))?;
    assert_eq!(actual, expected);
    Ok(())
}

#[tokio::test]
async fn explicit_roots_and_overlapping_lookups_keep_their_own_signal() -> Test {
    use ai_agent_sdk::{Cancel, skills::FileSystemSkillRoot};
    let root = login_home::Home::create()?;
    create(&root.0, "review")?;
    let folder = root.0.join("skills");
    let files = FileSystemSkills::default()
        .include_project_agents(false)
        .include_user_agents(false)
        .roots([FileSystemSkillRoot::new(&folder)])?
        .max_candidates(1)
        .max_root_entries(1);
    let cancel = Cancel::new();
    let interrupted = files.clone().with_cancel(cancel.clone());
    cancel.cancel("caller stopped");
    let (stopped, active) = tokio::join!(interrupted.list(), files.list());
    assert_eq!(stopped.err().ok_or("unexpected discovery")?.0, "caller stopped");
    let candidates = active?;
    let item = candidates.first().ok_or("missing skill")?;
    assert_eq!(item.source, "custom-1");
    let other = FileSystemSkills::default().roots([FileSystemSkillRoot::new(folder).source("other")])?;
    assert!(other.load(item).await.is_err());
    assert!(other.resolve(item.reference()).await?.is_none());
    Ok(())
}

#[tokio::test]
async fn file_plugin_activates_and_restores_through_the_public_catalog() -> Test {
    use ai_agent_sdk::skills::SkillCatalog;
    let root = login_home::Home::create()?;
    let path = create(&root.0, "ticket")?;
    let provider = FileSystemSkills::new(root.0.join("skills"), "team")?.plugin();
    let build = || SkillCatalog::builder().plugin(provider.clone()).build();
    let catalog = build()?;
    catalog.discover().await?;
    let skill = catalog.activate("ticket").await?.ok_or("missing body")?;
    assert_eq!(skill.instructions, "Read me.");
    let saved = catalog.activated_skill_references().pop().ok_or("no reference")?;
    let next = build()?;
    next.restore_reference(&saved).await?;
    assert_eq!(
        next.read_resource("ticket", "guide.md").await?.as_deref(),
        Some("details")
    );
    fs::write(path, "---\nname: ticket\ndescription: Changed.\n---\nRetired.")?;
    assert!(build()?.restore_reference(&saved).await.is_err());
    Ok(())
}
