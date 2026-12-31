//! Preserve a skill's distinct source and id on the activation notification.
use ai_agent_sdk::{
    HookData, HookEvent, HookInput,
    skills::{Skill, SkillCatalog},
};
use serde_json::{Value, json};
type Test = Result<(), Box<dyn std::error::Error>>;

#[test]
fn activation_reports_the_source_and_id_once() -> Test {
    let mut catalog = SkillCatalog::new([Skill::new("proofread", "Check spelling.", "Correct errors.")])?;
    for _ in 0..2 {
        catalog.activate("proofread").ok_or("skill not found")?;
    }
    let expected: Vec<Value> = serde_json::from_str(include_str!("hook_skill.json"))?;
    let mut calls = Vec::new();
    for skill in catalog.activated_summaries() {
        let input = HookInput::activated_skill(skill);
        assert_eq!(input.event, HookEvent::InstructionsLoaded);
        let HookData::InstructionsLoaded {
            source,
            id,
            load_reason,
            ..
        } = input.data()
        else {
            return Err("wrong payload".into());
        };
        calls.push(json!({"source":source,"id":id,"loadReason":load_reason}));
    }
    assert_eq!(calls, expected.into_iter().skip(1).collect::<Vec<_>>());
    Ok(())
}
