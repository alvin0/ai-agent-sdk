//! Shared persistence was introduced after 0.1.19. The fixture names the native TypeScript reference.
use ai_agent_sdk::{
    Agent, Chunk, Content, Error, Finish, MemoryStore, MemoryWrite, ModelRequest, StoreFuture, StoredMemory, Team,
    model_stream,
    team::{
        ManagedMemoryKind as Kind, ManagedMemoryNote as Note, RoleMemory, SpawnFork, Task, TeamMemoryOptions,
        TeamOptions, TeamStoreOptions, WorkerRole,
    },
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    future::pending,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{sync::Notify, time::timeout};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
#[derive(Default)]
struct Data {
    values: HashMap<String, StoredMemory>,
    projected: Vec<String>,
    calls: Vec<Value>,
}
#[derive(Clone, Default)]
struct Journal {
    fault: &'static str,
    entered: Arc<Notify>,
    dropped: Arc<AtomicBool>,
    data: Arc<Mutex<Data>>,
}
struct Live(Arc<AtomicBool>);
impl Drop for Live {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst)
    }
}

impl Journal {
    fn faulty(fault: &'static str) -> Self {
        Self {
            fault,
            ..Default::default()
        }
    }
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Data>, Error> {
        self.data.lock().map_err(|_| Error::host("store lock"))
    }
    async fn wait(&self) -> Result<(), Error> {
        let _guard = Live(self.dropped.clone());
        self.entered.notify_one();
        pending().await
    }
    fn open(&self, id: &str, requirement: &str) -> Test<Team> {
        let agent = Agent::builder("lead")
            .instructions("Lead.")
            .model("offline", "gpt-6-luna")
            .build()?;
        let handle = self.clone();
        let session = agent
            .session()
            .model_provider("offline", move |request| model_stream(handle.reply(request)));
        let mut blind = WorkerRole::new("blind", "Review independently.");
        blind.memory = Some(RoleMemory::Off);
        let options = TeamStoreOptions::new("tenant", "facts");
        let binding = if requirement == "best-effort" {
            options.best_effort()
        } else {
            options
        };
        Ok(Team::from_lead(session)
            .id(id)
            .options(TeamOptions {
                roles: vec![blind],
                memory: Some(TeamMemoryOptions {
                    max_items: Some(2),
                    ..Default::default()
                }),
                ..Default::default()
            })
            .memory_store(binding, self.clone())
            .open()?)
    }
}

impl MemoryStore for Journal {
    fn load(&self, key: String, max: usize) -> StoreFuture<'_, Option<StoredMemory>> {
        Box::pin(async move {
            self.lock()?.calls.push(json!(["load", key]));
            if self.fault == "hang-load" {
                self.wait().await?;
            }
            if self.fault == "load" {
                return Err(Error::host("offline"));
            }
            assert!(max > 0);
            Ok(self.lock()?.values.get(&key).cloned())
        })
    }
    fn commit(&self, key: String, input: MemoryWrite) -> StoreFuture<'_, String> {
        Box::pin(async move {
            self.lock()?.calls.push(json!(["commit", key, input.expected_revision]));
            if self.fault == "hang-save" {
                self.wait().await?;
            }
            if self.fault == "save" {
                return Err(Error::host("offline"));
            }
            let mut data = self.lock()?;
            if data.values.get(&key).map(|old| &old.revision) != input.expected_revision.as_ref() {
                return Err(Error::host("conflict"));
            }
            if self.fault == "stale"
                && let Some(old) = input.expected_revision
            {
                return Ok(old);
            }
            let revision = data.calls.len().to_string();
            data.values.insert(
                key,
                StoredMemory {
                    snapshot: input.snapshot,
                    revision: revision.clone(),
                },
            );
            Ok(revision)
        })
    }
}

async fn write(team: &Team, text: &str) -> Value {
    match team
        .consolidate_memory(|_| async { Ok(Note::new(Kind::Fact, text)) })
        .await
    {
        Ok(()) => json!("ok"),
        Err(Error::Tool { code, message }) => json!({"code":code,"message":message}),
        Err(e) => json!({"unexpected":e.to_string()}),
    }
}

fn fixture() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("team_shared_store.json"))?)
}

#[tokio::test]
async fn revisions_are_serialized_across_members_and_checked_across_teams() -> Test {
    let journal = Journal::default();
    let first = journal.open("red", "required")?;
    let stale = journal.open("red", "required")?;
    let other = journal.open("blue", "required")?;
    stale.run("read first").await?;
    let commits = tokio::join!(biased;write(&first,"one"),write(&first,"two"));
    let conflict = write(&stale, "obsolete").await;
    let full = write(&first, "overflow").await;
    assert_eq!(write(&other, "separate").await, "ok");
    first.close().await?;
    let restored = journal.open("red", "required")?;
    let notes = restored
        .memory()
        .await?
        .iter()
        .map(|row| json!([row.id, row.author, row.text]))
        .collect::<Vec<_>>();
    let actual = json!({"calls":journal.lock()?.calls,"notes":notes,"commits":commits,"conflict":conflict,"full":full});
    assert_eq!(&actual, fixture()?.get("isolation").ok_or("fixture")?);
    restored.close().await?;
    other.close().await?;
    stale.close().await?;
    Ok(())
}

#[tokio::test]
async fn failed_load_commit_and_replayed_revision_follow_the_binding_policy() -> Test {
    let mut errors = vec![];
    for fault in ["load", "save", "stale"] {
        for requirement in ["required", "best-effort"] {
            let journal = Journal::faulty(fault);
            let team = journal.open("red", requirement)?;
            let results = [write(&team, "first").await, write(&team, "second").await];
            errors
                .push(json!({"fault":fault,"requirement":requirement,"calls":journal.lock()?.calls,"results":results}));
            team.close().await?;
        }
    }
    assert_eq!(&json!(errors), fixture()?.get("errors").ok_or("fixture")?);
    Ok(())
}

#[tokio::test]
async fn close_cancels_a_store_without_holding_the_coordinator_lock() -> Test {
    let mut close = vec![];
    for fault in ["hang-load", "hang-save"] {
        let journal = Journal::faulty(fault);
        let team = journal.open("red", "required")?;
        let stop = async {
            journal.entered.notified().await;
            team.close().await
        };
        let (result, closed) = timeout(Duration::from_secs(2), async {
            tokio::join!(write(&team, "pending"), stop)
        })
        .await?;
        closed?;
        close.push(json!({"fault":fault,"calls":journal.lock()?.calls,"result":result,
            "aborted":journal.dropped.load(Ordering::SeqCst)}));
    }
    assert_eq!(&json!(close), fixture()?.get("close").ok_or("fixture")?);
    Ok(())
}

impl Journal {
    fn reply(&self, request: ModelRequest) -> [Chunk; 2] {
        if !request.system.contains("managed worker 'alpha'") {
            return [Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)];
        }
        let mut result = false;
        let mut texts = Vec::new();
        for block in request.messages.iter().flat_map(|m| m.blocks()) {
            match block {
                Content::Text(text) => texts.push(text),
                Content::ToolResult { .. } => result = true,
                _ => {}
            }
        }
        if let Ok(mut data) = self.lock() {
            data.projected.push(texts.join("\n"));
        }
        if !result {
            return [
                Chunk::tool_call(0, "n", "memory_note", json!({"kind":"fact","text":"worker note"})),
                Chunk::Finish(Finish::ToolCalls),
            ];
        }
        [Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)]
    }
}
fn shared(name: &str) -> Task {
    Task {
        name: name.into(),
        task: "review".into(),
        fork: Some(SpawnFork::Memory),
        ..Default::default()
    }
}

async fn refusal(team: &Team, task: Task) -> Test<String> {
    match team.spawn(task).await {
        Err(Error::Tool { code, message }) => {
            assert_eq!(code, "TEAM_INVALID_FORK");
            Ok(message)
        }
        _ => Err("expected invalid fork".into()),
    }
}

#[tokio::test]
async fn memory_fork_excludes_private_history_and_restores_the_worker_author() -> Test {
    let journal = Journal::default();
    let team = journal.open("red", "required")?;
    assert_eq!(write(&team, "shared note").await, "ok");
    team.run("private history").await?;
    let worker = team.spawn(shared("alpha")).await?;
    timeout(Duration::from_secs(3), worker.result()).await??;
    team.close().await?;
    let restored = journal.open("red", "required")?;
    let blind = refusal(
        &restored,
        Task {
            role: Some("blind".into()),
            ..shared("blocked")
        },
    )
    .await?;
    let conflict = refusal(
        &restored,
        Task {
            context: Some(ai_agent_sdk::team::SpawnContext::Fork),
            ..shared("conflict")
        },
    )
    .await?;
    let notes = restored
        .memory()
        .await?
        .iter()
        .map(|r| json!([r.author, r.text]))
        .collect::<Vec<_>>();
    restored.close().await?;
    let reference = fixture()?;
    let row = reference.get("fork").ok_or("fork")?;
    let data = journal.lock()?;
    assert_eq!(row.pointer("/blind/message"), Some(&json!(blind)));
    assert_eq!(row.pointer("/conflict/message"), Some(&json!(conflict)));
    assert_eq!(row.get("notes"), Some(&json!(notes)));
    assert_eq!(row.get("calls"), Some(&json!(data.calls)));
    for (key, text) in [
        ("private", "private history"),
        ("shared", "shared note"),
        ("updated", "worker note"),
    ] {
        assert_eq!(
            row.get(key),
            Some(&json!(data.projected.iter().any(|t| t.contains(text)))),
            "{key}"
        );
    }
    Ok(())
}

#[path = "team_shared_store/channels.rs"]
mod channels;
#[path = "team_shared_store/restart.rs"]
mod restart;
