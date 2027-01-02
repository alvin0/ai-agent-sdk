//! Model-visible skills, discovery, activation, lifecycle and durable references.
use ai_agent_sdk::{
    Agent, Chunk, Finish, Hook, HookData, HookEvent, HookOutput, ModelRequest, SessionBuilder,
    skills::{
        ResourceSummary, Skill, SkillCandidate, SkillCatalogSnapshot, SkillError, SkillLookupOptions,
        SkillProviderListOptions, SkillProviderPlugin, SkillReference, SkillResourceBase,
    },
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test = Result<(), Box<dyn std::error::Error>>;
type Reply<T> = Result<T, SkillError>;

#[derive(Default, Clone)]
struct Log(Arc<Mutex<Vec<Value>>>);
impl Log {
    fn push(&self, row: Value) -> usize {
        let mut rows = self.0.lock().unwrap_or_else(|e| e.into_inner());
        rows.push(row);
        rows.len()
    }
    fn rows(&self) -> Vec<Value> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

struct Registry(Log);
impl SkillProviderPlugin for Registry {
    fn id(&self) -> &str {
        "registry"
    }
    async fn list(&self, options: SkillProviderListOptions) -> Reply<SkillCatalogSnapshot> {
        self.0.push(json!(["list", options.lookup.cwd]));
        let row = SkillCandidate::new("help", "Support.", self.id(), "app")
            .name("Help")
            .locator(json!({"group":3}));
        Ok(SkillCatalogSnapshot::new("v1", [row]))
    }
    async fn load(&self, reference: SkillReference, _: SkillLookupOptions) -> Reply<Option<Skill>> {
        self.0.push(json!(["load", reference.id]));
        let skill = Skill::new(&reference.id, "Details.", "Assist.")
            .resource_base(SkillResourceBase::Opaque("docs".into()))
            .manifest([ResourceSummary::new("guide.md")])?;
        Ok(Some(skill))
    }
    async fn read_resource(
        &self,
        reference: SkillReference,
        path: String,
        _: SkillLookupOptions,
    ) -> Reply<Option<String>> {
        self.0.push(json!(["read", reference.id, path]));
        Ok(Some("Advice.".into()))
    }
}

fn step(n: usize) -> Vec<Chunk> {
    let load = |index, name, id| Chunk::raw_call(index, name, "load_skill", json!({"skillId":id}).to_string());
    let mut calls = match n {
        1 => vec![load(0, "a", "help"), load(1, "local", "inline")],
        2 => vec![load(0, "b", "help")],
        3 | 5 => vec![Chunk::raw_call(
            0,
            if n == 3 { "c" } else { "d" },
            "read_skill_resource",
            r#"{"skillId":"help","path":"guide.md","section":null}"#,
        )],
        _ => {
            return vec![
                Chunk::text_start(0),
                Chunk::delta(0, "ok"),
                Chunk::text_end(0, "ok"),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::Stop),
            ];
        }
    };
    calls.extend([Chunk::usage(5, 2), Chunk::Finish(Finish::ToolCalls)]);
    calls
}

fn setup(agent: &Agent, calls: &Log, requests: &Log, batch: bool) -> SessionBuilder {
    let calls = calls.clone();
    let requests = requests.clone();
    let mut builder = agent.session();
    if batch {
        let before = calls.clone();
        let after = calls.clone();
        builder = builder
            .after_tool_batch(move |_| {
                before.push(json!("turn-batch"));
                std::future::ready(())
            })
            .lifecycle_hook(Hook::new(HookEvent::PostToolBatch), move |_| {
                after.push(json!("post-batch"));
                std::future::ready(Ok(HookOutput::default()))
            });
    }
    builder
        .skill_cwd("/project")
        .skill(Skill::new("inline", "Notes.", "Apply."))
        .lifecycle_hook(Hook::new(HookEvent::InstructionsLoaded), move |input| {
            let calls = calls.clone();
            async move {
                if let HookData::InstructionsLoaded {
                    source,
                    id,
                    load_reason,
                    ..
                } = input.data()
                {
                    calls.push(json!(["hook", source, id, load_reason]));
                }
                Ok(HookOutput::default())
            }
        })
        .model_provider("p", move |request: ModelRequest| {
            let names = request.tools.iter().map(|t| t.name.as_str()).collect::<Vec<_>>();
            let seq = requests.push(json!([request.system.as_ref(), names]));
            futures_util::stream::iter(step(seq).into_iter().map(Ok))
        })
}

async fn scenario(batch: bool) -> Result<Value, Box<dyn std::error::Error>> {
    let calls = Log::default();
    let requests = Log::default();
    let agent = Agent::builder("desk")
        .model("p", "test")
        .instructions("Policy.")
        .skill_plugin(Registry(calls.clone()))
        .build()?;
    let mut session = setup(&agent, &calls, &requests, batch).open()?;
    let first = session.run("One.").await?;
    let saved = serde_json::to_value(session.snapshot()?)?;
    let mut resumed = setup(&agent, &calls, &requests, batch).restore(serde_json::from_value(saved.clone())?)?;
    let before = serde_json::to_value(resumed.snapshot()?)?;
    let second = resumed.run("Again.").await?;
    let after = serde_json::to_value(resumed.snapshot()?)?;
    let actual = json!({
        "log":calls.rows(),"requests":requests.rows(),
        "saved":saved.get("skills"),"before":before.get("skills"),"after":after.get("skills"),
        "replies":[first.text,second.text],
    });
    Ok(actual)
}

#[tokio::test]
async fn tools_load_once_per_hook_and_resume_before_the_first_request() -> Test {
    let actual = json!([scenario(false).await?, scenario(true).await?]);
    let expected: Value = serde_json::from_str(include_str!("skill_session.json"))?;
    assert_eq!(actual, expected);
    Ok(())
}

struct Pending {
    entered: tokio::sync::mpsc::UnboundedSender<ai_agent_sdk::Cancel>,
    release: Arc<tokio::sync::Notify>,
}

impl SkillProviderPlugin for Pending {
    fn id(&self) -> &str {
        "pending"
    }
    async fn list(&self, options: SkillProviderListOptions) -> Reply<SkillCatalogSnapshot> {
        let _ = self.entered.send(options.lookup.cancel);
        self.release.notified().await;
        Ok(SkillCatalogSnapshot::new("v1", []))
    }
    async fn load(&self, _: SkillReference, _: SkillLookupOptions) -> Reply<Option<Skill>> {
        Ok(None)
    }
}

async fn listing(
    run: &mut ai_agent_sdk::Run<'_>,
    requests: &mut tokio::sync::mpsc::UnboundedReceiver<ai_agent_sdk::Cancel>,
) -> Option<ai_agent_sdk::Cancel> {
    loop {
        tokio::select! {
            signal=requests.recv()=>return signal,
            event=run.next()=>if !matches!(event,Some(Ok(_))){return None},
        }
    }
}

#[tokio::test]
async fn cancelled_poll_keeps_discovery_but_dropping_the_run_cancels_only_its_provider() -> Test {
    let (entered, mut requests) = tokio::sync::mpsc::unbounded_channel();
    let release = Arc::new(tokio::sync::Notify::new());
    let agent = Agent::builder("desk")
        .model("p", "test")
        .skill_plugin(Pending {
            entered,
            release: release.clone(),
        })
        .build()?;
    let open = || {
        agent
            .session()
            .model_provider("p", |_: ModelRequest| {
                futures_util::stream::iter(step(6).into_iter().map(Ok))
            })
            .open()
    };
    let mut one = open()?;
    let mut two = open()?;
    let mut first = one.stream("one");
    let mut second = two.stream("two");
    let mut signals = Vec::new();
    for run in [&mut first, &mut second] {
        let signal = tokio::time::timeout(std::time::Duration::from_secs(3), listing(run, &mut requests))
            .await?
            .ok_or("discovery never started")?;
        signals.push(signal);
    }
    drop(first);
    assert!(signals.first().and_then(ai_agent_sdk::Cancel::reason).is_some());
    assert!(signals.last().and_then(ai_agent_sdk::Cancel::reason).is_none());
    release.notify_one();
    let result = tokio::time::timeout(std::time::Duration::from_secs(3), second.finish()).await??;
    assert_eq!(result.text.as_str(), "ok");
    assert!(requests.try_recv().is_err());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn discovery_deadline_interrupts_an_unresponsive_listing() -> Test {
    let (entered, mut requests) = tokio::sync::mpsc::unbounded_channel();
    let options = ai_agent_sdk::skills::AgentSkillOptions {
        operation_timeout_ms: Some(50),
        ..Default::default()
    };
    let agent = Agent::builder("desk")
        .model("p", "test")
        .skill_options(options)
        .skill_plugin(Pending {
            entered,
            release: Arc::default(),
        })
        .build()?;
    let mut session = agent
        .session()
        .model_provider("p", |_: ModelRequest| {
            futures_util::stream::iter(step(6).into_iter().map(Ok))
        })
        .open()?;
    let result = tokio::time::timeout(std::time::Duration::from_secs(2), session.run("one")).await?;
    assert!(result.is_err());
    assert!(requests.try_recv()?.reason().is_some());
    Ok(())
}

#[tokio::test]
async fn discovers_skills_before_each_manual_checkpoint() -> Test {
    let calls = Log::default();
    let agent = Agent::builder("desk")
        .model("p", "test")
        .instructions("Policy.")
        .skill_plugin(Registry(calls.clone()))
        .compaction(Some(ai_agent_sdk::Compaction {
            auto: false,
            ..Default::default()
        }))
        .build()?;
    let mut session = agent
        .session()
        .skill_cwd("/project")
        .model_provider("p", |_: ModelRequest| {
            ai_agent_sdk::model_stream([Chunk::Finish(Finish::Stop)])
        })
        .open()?;
    let mut results = Vec::new();
    for _ in 0..2 {
        results.push(
            session
                .compact(std::time::Duration::from_secs(5))
                .await?
                .map(|item| item.summary),
        );
    }
    let expected: Value = serde_json::from_str(include_str!("skill_compaction.json"))?;
    assert_eq!(json!({"log":calls.rows(), "results":results}), expected);
    Ok(())
}
