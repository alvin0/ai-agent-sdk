//! Provider effects and restorable activations recorded through the public TypeScript catalog.
use ai_agent_sdk::skills::{
    ResourceSummary, Skill, SkillCandidate, SkillCatalog, SkillCatalogError, SkillCatalogSnapshot, SkillError,
    SkillLookupOptions, SkillProvider, SkillProviderListOptions, SkillProviderPlugin, SkillReference,
    SkillResourceBase,
};
use ai_agent_sdk::{
    Cancel, Tool, ToolContext,
    skills::{AgentSkillOptions, SkillTools},
};
use futures_util::FutureExt;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

type Reply<T> = Result<T, SkillError>;
type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Default, Clone)]
struct Trace(Arc<Mutex<Vec<Value>>>);

impl Trace {
    fn push(&self, entry: Value) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(entry);
    }

    fn take(&self) -> Vec<Value> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

struct Registry {
    changed: Arc<AtomicBool>,
    log: Trace,
}

fn candidate(id: &str, provider: &str) -> SkillCandidate {
    SkillCandidate::new(id, "Support.", provider, "app")
        .name("Help")
        .user_invocable(false)
}

impl SkillProviderPlugin for Registry {
    fn id(&self) -> &str {
        "registry"
    }

    async fn list(&self, options: SkillProviderListOptions) -> Reply<SkillCatalogSnapshot> {
        self.log.push(json!(["list", options.allowed_skill_ids]));
        let revision = if self.changed.load(Ordering::SeqCst) {
            "v2"
        } else {
            "v1"
        };
        let item = |id| candidate(id, self.id()).locator(json!({"group":3}));
        Ok(SkillCatalogSnapshot::new(
            revision,
            [item("help"), item("invalid").name("")],
        ))
    }

    async fn load(&self, reference: SkillReference, _: SkillLookupOptions) -> Reply<Option<Skill>> {
        self.log.push(json!(["load", reference]));
        let skill = Skill::new(&reference.id, "Details.", "Assist.")
            .resource_base(SkillResourceBase::Opaque("docs".into()))
            .manifest([ResourceSummary::new("examples.md")])?;
        Ok(Some(skill))
    }

    async fn read_resource(
        &self,
        reference: SkillReference,
        path: String,
        _: SkillLookupOptions,
    ) -> Reply<Option<String>> {
        self.log.push(json!(["read", reference, path]));
        Ok(Some("Examples.".into()))
    }
}

struct Local;

impl SkillProvider for Local {
    fn id(&self) -> &str {
        "local"
    }

    async fn list(&self, _: SkillProviderListOptions) -> Reply<Vec<SkillCandidate>> {
        Ok(vec![candidate("old", self.id())])
    }

    async fn load(&self, candidate: SkillCandidate, _: SkillLookupOptions) -> Reply<Option<Skill>> {
        Ok(Some(Skill::new(&candidate.summary.id, "Old.", "Edit.")))
    }
}

#[tokio::test]
async fn discover_load_read_restore_and_retire() -> Test {
    let changed = Arc::<AtomicBool>::default();
    let log = Trace::default();
    let diagnostics = Trace::default();
    let observer = diagnostics.clone();
    let catalog = SkillCatalog::builder()
        .skill(Skill::new("direct", "Direct.", "Apply."))
        .plugin(Registry {
            changed: changed.clone(),
            log: log.clone(),
        })
        .provider(Local)
        .allowed_skill_ids(["help", "direct", "old"])
        .on_diagnostic(move |item| observer.push(json!(item)))
        .build()?;
    let listed = catalog.discover().await?;
    let help = catalog.activate("help").await?;
    let old = catalog.activate("old").await?;
    let read = catalog.read_resource("help", "examples.md").await?;
    let resources = catalog.activated_resources("help");
    let active = catalog.activated_summaries();
    let refs = catalog.activated_skill_references();
    catalog.clear_activations();
    let saved = catalog.validate_reference_owner(refs.first().ok_or("missing reference")?)?;
    let restored = catalog.restore_reference(&saved).await?;
    let renewed = catalog.activated_skill_references();
    let tools = SkillTools::for_catalog(catalog.clone(), AgentSkillOptions::default())?;
    let [_, search, _] = tools.definitions();
    let search = search
        .prepare(
            json!({"skillId":"help","query":"Examples"}),
            ToolContext::new("p", 1, 1, Cancel::new()),
        )?
        .body
        .await?;
    changed.store(true, Ordering::SeqCst);
    catalog.discover().await?;
    let after = catalog.activated_summaries();
    let report = json!({
        "limits":ai_agent_sdk::skills::SKILL_CANDIDATE_LIMITS,"checks":checks().await?,"search":search,
        "listed":listed,"help":help,"old":old,"read":read,"resources":resources,"active":active,
        "refs":refs,"restored":restored,"renewed":renewed,"after":after,
        "diagnostics":diagnostics.take(),"log":log.take()
    });
    let expected: Value = serde_json::from_str(include_str!("skill_catalog.json"))?;
    assert_eq!(report, expected);
    Ok(())
}

async fn checks() -> Result<Value, Box<dyn std::error::Error>> {
    let plugin = || Registry {
        log: Trace::default(),
        changed: Arc::default(),
    };
    let builder = || SkillCatalog::builder().skill(Skill::new("direct", "Direct.", "Apply."));
    let strict = builder().plugin(plugin()).strict_candidates(true).build()?;
    let duplicate = builder()
        .plugin(plugin())
        .plugin(plugin())
        .build()
        .err()
        .ok_or("duplicate provider")?;
    let missing = builder().allowed_skill_ids(["help"]).build()?;
    let cancel = Cancel::new();
    cancel.cancel("leave");
    let aborted = builder().plugin(plugin()).build()?.with_cancel(cancel);
    let error =
        |error: Option<SkillCatalogError>| error.ok_or("expected discovery failure").map(|error| error.to_string());
    Ok(json!({
        "strict":error(strict.discover().await.err())?,
        "duplicate":duplicate.to_string(),
        "missing":error(missing.discover().await.err())?,
        "aborted":error(aborted.discover().await.err())?,
    }))
}

struct QueueProbe {
    started: Arc<tokio::sync::Notify>,
    finish: Arc<tokio::sync::Notify>,
}

impl SkillProviderPlugin for QueueProbe {
    fn id(&self) -> &str {
        "probe"
    }

    async fn list(&self, _: SkillProviderListOptions) -> Reply<SkillCatalogSnapshot> {
        self.started.notify_one();
        self.finish.notified().await;
        Ok(SkillCatalogSnapshot::new("v", []))
    }

    async fn load(&self, _: SkillReference, _: SkillLookupOptions) -> Reply<Option<Skill>> {
        Ok(None)
    }
}

#[tokio::test]
async fn abandoned_waiter_never_detaches_an_ongoing_discovery() -> Test {
    let started = Arc::<tokio::sync::Notify>::default();
    let finish = Arc::<tokio::sync::Notify>::default();
    let catalog = SkillCatalog::builder()
        .plugin(QueueProbe {
            started: started.clone(),
            finish: finish.clone(),
        })
        .build()?;
    let first = catalog.clone();
    let held = tokio::spawn(async move { first.discover().await });
    started.notified().await;

    let signal = Cancel::new();
    let queued = catalog.clone().with_cancel(signal.clone());
    let mut pending = std::pin::pin!(queued.discover());
    assert!(pending.as_mut().now_or_never().is_none());
    signal.cancel("skip");
    assert_eq!(pending.await.err().ok_or("continued")?.to_string(), "skip");
    let mut later = std::pin::pin!(catalog.discover());
    assert!(later.as_mut().now_or_never().is_none());
    let mut observed = std::pin::pin!(started.notified());
    assert!(observed.as_mut().now_or_never().is_none());
    finish.notify_one();
    held.await??;
    assert!(later.as_mut().now_or_never().is_none());
    observed.await;
    finish.notify_one();
    later.await?;
    Ok(())
}

struct Slow {
    version: Arc<AtomicBool>,
    release: Arc<tokio::sync::Notify>,
}

impl SkillProviderPlugin for Slow {
    fn id(&self) -> &str {
        "slow"
    }

    async fn list(&self, _: SkillProviderListOptions) -> Reply<SkillCatalogSnapshot> {
        let revision = if self.version.load(Ordering::SeqCst) { "b" } else { "a" };
        Ok(SkillCatalogSnapshot::new(revision, [candidate("help", self.id())]))
    }

    async fn load(&self, reference: SkillReference, _: SkillLookupOptions) -> Reply<Option<Skill>> {
        self.release.notified().await;
        Ok(Some(Skill::new(&reference.id, "Help.", "Old.")))
    }
}

#[tokio::test]
async fn rediscovery_invalidates_a_pending_activation() -> Test {
    let version = Arc::new(AtomicBool::new(false));
    let release = Arc::<tokio::sync::Notify>::default();
    let catalog = SkillCatalog::builder()
        .plugin(Slow {
            version: version.clone(),
            release: release.clone(),
        })
        .build()?;
    catalog.discover().await?;
    let mut pending = std::pin::pin!(catalog.activate("help"));
    assert!(pending.as_mut().now_or_never().is_none());
    version.store(true, Ordering::SeqCst);
    catalog.discover().await?;
    release.notify_one();
    let error = pending.await.err().ok_or("activated stale skill")?;
    assert_eq!(
        error.to_string(),
        "skill 'help' changed while its instructions were loading; load it again"
    );
    assert!(!catalog.is_activated("help"));
    Ok(())
}

type Linked = Arc<std::sync::OnceLock<std::sync::Weak<ai_agent_sdk::skills::RuntimeSkillCatalog>>>;

struct Reentrant(Linked);

impl Reentrant {
    fn catalog(&self) -> Reply<Arc<ai_agent_sdk::skills::RuntimeSkillCatalog>> {
        self.0
            .get()
            .and_then(std::sync::Weak::upgrade)
            .ok_or_else(|| SkillError("catalog not available".into()))
    }
}

impl SkillProviderPlugin for Reentrant {
    fn id(&self) -> &str {
        "linked"
    }

    async fn list(&self, _: SkillProviderListOptions) -> Reply<SkillCatalogSnapshot> {
        let current = self.catalog()?.summaries();
        assert_eq!(current.first().map(|s| s.id.as_str()), Some("inline"));
        Ok(SkillCatalogSnapshot::new(
            "v1",
            [SkillCandidate::new("remote", "Remote.", self.id(), "app")],
        ))
    }

    async fn load(&self, reference: SkillReference, _: SkillLookupOptions) -> Reply<Option<Skill>> {
        let catalog = self.catalog()?;
        let row = catalog
            .load("inline")
            .await
            .map_err(|err| SkillError(err.to_string()))?;
        Ok(row.map(|inline| Skill::new(&reference.id, "Remote.", &inline.instructions)))
    }
}

#[tokio::test]
async fn provider_can_inspect_and_load_from_its_own_catalog() -> Test {
    let link = Linked::default();
    let catalog = Arc::new(
        SkillCatalog::builder()
            .skill(Skill::new("inline", "Local.", "Use it."))
            .plugin(Reentrant(link.clone()))
            .build()?,
    );
    link.set(Arc::downgrade(&catalog)).map_err(|_| "duplicate binding")?;
    catalog.discover().await?;
    let loaded = catalog.activate("remote").await?.ok_or("missing remote")?;
    assert_eq!(loaded.instructions, "Use it.");
    Ok(())
}
