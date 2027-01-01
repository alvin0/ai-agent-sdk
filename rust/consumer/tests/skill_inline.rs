//! Ordinary catalog behaviour for definitions with embedded resources.
use ai_agent_sdk::skills::{Skill, SkillCatalog, SkillError};

#[test]
fn charges_instructions_even_when_the_summary_fits() {
    let skill = Skill::new("guide", "Read.", &"a".repeat(500));
    assert!(SkillCatalog::with_limits([skill], 1, 485).is_err());
}

#[test]
fn discovery_and_activation_list_by_identity() -> Result<(), SkillError> {
    let mut catalog = SkillCatalog::new(["zulu", "alpha"].map(|id| Skill::new(id, "Read.", "Body.")))?;
    catalog.activate("zulu");
    catalog.activate("alpha");
    assert_eq!(catalog.summaries().first().map(|row| row.id.as_str()), Some("alpha"));
    assert_eq!(
        catalog.activated_summaries().first().map(|row| row.id.as_str()),
        Some("alpha")
    );
    Ok(())
}

#[test]
fn inline_paths_use_dictionary_order() -> Result<(), SkillError> {
    let skill = Skill::new("guide", "Read.", "Body.")
        .resource("B.md", "one")?
        .resource("a.md", "two")?;
    assert_eq!(
        skill.resource_manifest.first().map(|item| item.path.as_str()),
        Some("a.md")
    );
    Ok(())
}
