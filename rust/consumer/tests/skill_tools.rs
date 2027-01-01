//! Public model tool schemas, execution, resource boundaries and metadata.
use ai_agent_sdk::{
    Cancel, Error, Tool, ToolContext, ToolResult,
    skills::{AgentSkillOptions, Skill, SkillCatalog, SkillTools},
};
use serde_json::{Value, json};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

async fn call(tool: &impl Tool, args: Value) -> Test<Value> {
    let metadata = tool.metadata(&args).ok_or("missing skill metadata")?;
    let context = ToolContext::new("call", 1, 1, Cancel::new());
    let body = tool.prepare(args, context)?.body.await;
    let mut result = match body {
        Ok(value) => ToolResult::success(value)?,
        Err(Error::Tool { code, message }) => ToolResult::failed(code, message)?,
        Err(error) => return Err(error.into()),
    };
    metadata.rendered(&mut result);
    metadata.reviewed(&mut result);
    let fields = serde_json::to_value(&result)?;
    let meta = fields.get("meta");
    Ok(if let Some(error) = fields.get("error") {
        json!({"meta":meta,"message":error.get("message")})
    } else {
        json!({"meta":meta,"value":fields.get("value")})
    })
}

#[tokio::test]
async fn load_search_read_match_typescript() -> Test {
    let guide = Skill::new("guide", "Triage.", "Assess first.")
        .name("Guide")
        .when_to_use("For incidents.")
        .resource("level.md", "# Levels\nStart.\n## High\nPage now.\n## Low\nWait.")?;
    let hidden = Skill::new("hidden", "Internal.", "Secret.").model_invocable(false);
    let catalog = SkillCatalog::new([guide, hidden])?;
    let options = AgentSkillOptions::default();
    let prompt = options.render_catalog("Policy.", catalog.summaries())?;
    let tools = SkillTools::new(catalog, options.clone())?;
    let [load, search, read] = tools.definitions();
    let schemas = [load.schema(), search.schema(), read.schema()];
    let args = |section: Option<&str>, offset: u32, max: u32| json!({"skillId":"guide","path":"level.md","section":section,"offset":offset,"maxChars":max});
    let selected = json!({"skillId":"guide"});
    let actual = json!({
        "options":options,"prompt":prompt,"schemas":schemas,
        "before":call(&read,args(None,0,80)).await?,
        "missing":call(&load,json!({"skillId":"unknown"})).await?,
        "denied":call(&load,json!({"skillId":"hidden"})).await?,
        "load":call(&load,selected.clone()).await?,
        "repeat":call(&load,selected).await?,
        "search":call(&search,json!({"skillId":"guide","query":"Page"})).await?,
        "whole":call(&read,args(None,0,80)).await?,
        "section":call(&read,args(Some("High"),0,80)).await?,
        "chunk":call(&read,args(Some("High"),2,5)).await?,
    });
    let expected: Value = serde_json::from_str(include_str!("skill_tools.json"))?;
    assert_eq!(actual, expected);
    Ok(())
}

#[tokio::test]
async fn limits_and_cancellation_apply_before_activation() -> Test {
    let options = AgentSkillOptions {
        operation_timeout_ms: Some(1200),
        search_limit: 1,
        ..Default::default()
    };
    let guide = Skill::new("guide", "Triage.", "Assess first.").resource("role.md", "Page one.\nPage two.")?;
    let tools = SkillTools::from_skills([guide], options)?;
    let [load, search, _] = tools.definitions();
    assert_eq!(load.schema().timeout, Some(std::time::Duration::from_millis(1200)));
    let signal = Cancel::new();
    let context = ToolContext::new("c", 1, 1, signal.clone());
    let prepared = load.prepare(json!({"skillId":"guide"}), context)?;
    signal.cancel("leave");
    assert!(matches!(prepared.body.await, Err(Error::Cancelled{reason}) if reason=="leave"));
    assert!(tools.activated_summaries().is_empty());
    let first = call(&load, json!({"skillId":"guide"}));
    let next = call(&load, json!({"skillId":"guide"}));
    let (first, next) = tokio::join!(first, next);
    assert_eq!(first?, next?);
    assert_eq!(tools.activated_summaries().len(), 1);
    let data = call(&search, json!({"skillId":"guide","query":"Page"})).await?;
    assert_eq!(data.get("value"), Some(&json!("guide/role.md:1 [(root)] Page one.")));
    let invalid = AgentSkillOptions {
        search_limit: 0,
        ..Default::default()
    };
    assert!(invalid.validate().is_err());
    Ok(())
}
