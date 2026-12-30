//! Catalog and file source semantics measured on the public TypeScript SDK.
mod login_home;
use ai_agent_sdk::skills::{FileSystemSkills, Skill, SkillCatalog};
use serde_json::{Value, json};
use std::{error::Error, fs};

type Test<T = ()> = Result<T, Box<dyn Error>>;
const PATH: &str = "references/steps.md";

fn local() -> Test<Value> {
    let first = Skill::new("first", "First skill.", "Start here.")
        .name("First")
        .resource(PATH, "alpha")?
        .resource("other.md", "🍎")?;
    let second = Skill::new("second", "Second skill.", "Finish.");
    let mut catalog = SkillCatalog::new([first, second])?;
    let listed = catalog.summaries().to_vec();
    let before = catalog.is_activated("first");
    let loaded = catalog.activate("first").ok_or("not available")?;
    let instructions = loaded.instructions.clone();
    let manifest = loaded.resource_manifest.clone();
    let missing = catalog.load("absent").map(|x| x.instructions.clone());
    let after = catalog.is_activated("first");
    let active = catalog.activated_summaries();
    Ok(json!({"listed":listed,"before":before,"after":after,"missing":missing,
        "instructions":instructions,"manifest":manifest,"active":active}))
}

async fn files() -> Test<Value> {
    let root = login_home::Home::create()?;
    let directory = root.0.join("review");
    fs::create_dir_all(directory.join("references"))?;
    let text = [
        "---",
        "name: review",
        "description: Review a change.",
        "metadata:",
        "  when_to_use: Before release.",
        "---",
        "# Review",
        "Use the checklist.",
        "",
    ]
    .join("\n");
    fs::write(directory.join("SKILL.md"), text)?;
    fs::write(directory.join(PATH), "First\nSecond\n")?;
    let provider = FileSystemSkills::new(root.0.clone(), "project-agents")?;
    let candidates = provider.list().await?;
    let item = candidates.first().ok_or("missing skill")?;
    let loaded = provider.load(item).await?.ok_or("missing definition")?;
    let resource = provider.read_resource(item, PATH).await?;
    Ok(json!({"id":item.id,"name":item.name,"description":item.description,
       "whenToUse":item.when_to_use,"source":item.source,"invocation":item.invocation,"provider":item.provider,
       "instructions":loaded.instructions,"manifest":loaded.resource_manifest,"resource":resource}))
}

#[tokio::test]
async fn activation_and_resources_match_typescript() -> Test {
    let reference: Value = serde_json::from_str(include_str!("skill_sources.json"))?;
    assert_eq!(json!({"local":local()?,"files":files().await?}), reference);
    Ok(())
}

#[test]
fn refresh_preserves_only_unchanged_activations() -> Test {
    let first = Skill::new("first", "One", "one");
    let second = Skill::new("second", "Two", "two");
    assert!(SkillCatalog::new([first.clone(), first.clone()]).is_err());
    assert!(first.clone().resource("../other", "outside").is_err());
    let mut catalog = SkillCatalog::new([first.clone(), second.clone()])?;
    catalog.activate("first").ok_or("missing first")?;
    catalog.activate("second").ok_or("missing second")?;
    let changed = second.resource("details.md", "updated")?;
    catalog.replace(SkillCatalog::new([changed, first])?);
    assert!(catalog.is_activated("first"));
    assert!(!catalog.is_activated("second"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn reject_lossy_roots_before_discovery() -> Test {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let invalid = OsString::from_vec(vec![0xff]);
    assert!(FileSystemSkills::new(&invalid, "project-agents").is_err());
    let valid = FileSystemSkills::new("skills", "project-agents")?;
    assert!(valid.root(invalid, "other").is_err());
    Ok(())
}
