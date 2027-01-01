//! Inline skill definitions, manifest precedence, activation order and charging.
use ai_agent_sdk::skills::{ResourceSummary, Skill, SkillCatalog, SkillResourceBase};
use serde_json::{Value, json};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn alpha() -> Skill {
    Skill::new("alpha", "First.", "Read.")
}

fn review() -> Test<Skill> {
    Ok(Skill::new("review", "Final review.", "Check.")
        .when_to_use("After editing.")
        .user_invocable(false)
        .source("app")
        .provider("handbook")
        .resource_base(SkillResourceBase::Opaque("review:1".into()))
        .path("v1/review")
        .metadata([("version".into(), json!(2))])
        .resource("B.md", "one")?
        .resource("a.md", "two 🍎")?
        .manifest([
            ResourceSummary::new("a.md").size_bytes(12),
            ResourceSummary::new("appendix.md").size_bytes(123),
        ])?)
}

#[test]
fn publishes_and_charges_the_definition_like_typescript() -> Test {
    let skill = review()?;
    let mut catalog = SkillCatalog::new([skill.clone(), alpha()])?;
    catalog.activate("review").ok_or("missing review")?;
    catalog.activate("alpha").ok_or("missing alpha")?;
    let bytes = u32::try_from(serde_json::to_vec(&skill)?.len())?;
    let limited = |limit| SkillCatalog::with_limits([skill.clone()], 2, limit);
    let exact = limited(bytes)?.summaries().len();
    let too_large = limited(bytes - 1).err().ok_or("unbilled body")?;
    let repeated = alpha()
        .manifest([ResourceSummary::new("one"), ResourceSummary::new("one")])
        .err()
        .ok_or("duplicate manifest path")?;
    let error = skill
        .summary
        .validate_candidate_for("foreign")
        .err()
        .ok_or("wrong owner")?;
    let zero_bytes = limited(0).err().ok_or("zero bytes accepted")?;
    let zero_count = SkillCatalog::with_limits([skill.clone()], 0, bytes)
        .err()
        .ok_or("zero count accepted")?;
    let mut invalid = alpha();
    invalid.resource_manifest.push(ResourceSummary::new("../hidden"));
    let bad = SkillCatalog::new([invalid]).err().ok_or("unvalidated manifest")?;
    let result = json!({
        "invalidManifest":bad.0,
        "zeroBytes":zero_bytes.0,"zeroCount":zero_count.0,
        "mismatch": { "reason": error.reason, "message": error.to_string() },
        "listed":catalog.summaries(), "active":catalog.activated_summaries(), "review":skill,
        "bytes":bytes, "exact":exact, "tooLarge":too_large.0, "repeated":repeated.0
    });
    let reference: Value = serde_json::from_str(include_str!("skill_definitions.json"))?;
    assert_eq!(result, reference);
    Ok(())
}
