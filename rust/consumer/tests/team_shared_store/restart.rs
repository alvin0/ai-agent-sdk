//! Exercise both bindings against one revisioned record from two independent consumers.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, MemoryStore, MemoryWrite, ModelRequest, StoreFuture, StoredMemory, Team, model_stream,
    team::{
        BoardPost, ManagedBoardChannel, ManagedMemoryKind, ManagedMemoryNote, ManagedMessageBoardOptions, ReadPost,
        TeamOptions, TeamStoreOptions,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{Seek, Write},
    path::PathBuf,
    process::Command,
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
const CHILD: &str = "SDK_TEST_TEAM_RESTART_FILE";

#[derive(Serialize, Deserialize)]
struct Row {
    revision: u32,

    snapshot: ai_agent_sdk::MemorySnapshot,
}

#[derive(Clone)]
struct FileStore(PathBuf);
type Records = BTreeMap<String, Row>;

fn file_error(error: impl std::fmt::Display) -> Error {
    Error::host(error.to_string())
}

impl FileStore {
    fn read(&self) -> Result<(File, Records), Error> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.0)
            .map_err(file_error)?;
        file.lock().map_err(file_error)?;
        let data = serde_json::from_reader(&mut file).map_err(file_error)?;
        Ok((file, data))
    }
}
impl MemoryStore for FileStore {
    fn load(&self, key: String, _: usize) -> StoreFuture<'_, Option<StoredMemory>> {
        Box::pin(async move {
            let (_file, mut data) = self.read()?;
            Ok(data.remove(&key).map(|row| StoredMemory {
                snapshot: row.snapshot,
                revision: row.revision.to_string(),
            }))
        })
    }
    fn commit(&self, key: String, write: MemoryWrite) -> StoreFuture<'_, String> {
        Box::pin(async move {
            let (mut file, mut data) = self.read()?;
            let prior = data.get(&key).map(|row| row.revision);
            if write.expected_revision != prior.map(|n| n.to_string()) {
                return Err(Error::host("stale writer"));
            }
            let revision = prior
                .unwrap_or_default()
                .checked_add(1)
                .ok_or_else(|| Error::host("full"))?;
            data.insert(
                key,
                Row {
                    revision,
                    snapshot: write.snapshot,
                },
            );
            let bytes = serde_json::to_vec(&data).map_err(file_error)?;
            file.rewind().map_err(file_error)?;
            file.set_len(0).map_err(file_error)?;
            file.write_all(&bytes).map_err(file_error)?;
            file.sync_all().map_err(file_error)?;
            Ok(revision.to_string())
        })
    }
}
fn open(path: PathBuf) -> Test<Team> {
    let agent = Agent::builder("lead").model("offline", "gpt-6-luna").build()?;

    let state = std::sync::atomic::AtomicU32::new(0);
    let session = agent.session().model_provider("offline", move |_: ModelRequest| {
        let next = state.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let chunks = if next == 0 {
            [
                Chunk::tool_call(
                    0,
                    "p",
                    "post",
                    serde_json::json!({"channel":"dev","request_id":"first","text":"from the model"}),
                ),
                Chunk::Finish(Finish::ToolCalls),
            ]
        } else {
            [Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)]
        };
        model_stream(chunks)
    });
    let options = TeamOptions {
        message_board: Some(ManagedMessageBoardOptions::new([ManagedBoardChannel::new("dev")])),
        ..Default::default()
    };
    let store = FileStore(path);
    Ok(Team::from_lead(session)
        .lead_name("lead")
        .id("project")
        .options(options)
        .message_board_store(TeamStoreOptions::new("org", "board"), store.clone())
        .memory_store(TeamStoreOptions::new("org", "notes"), store)
        .open()?)
}

async fn second(path: PathBuf) -> Test {
    let team = open(path)?;
    let board = team.message_board();
    let first = board.read_post("lead", ReadPost::new("p1")).await?;
    assert_eq!(first.text, "from the model");
    assert_eq!(team.memory().await?.first().ok_or("missing note")?.text, "ready");
    let replay = board
        .post("lead", BoardPost::new("dev", "first", "from the model"))
        .await?;
    assert_eq!(replay.post_id, "p1");
    let reply = board
        .post("lead", BoardPost::new("dev", "second", "confirmed").thread("p1"))
        .await?;
    assert_eq!(reply.post_id, "p2");
    team.close().await?;
    Ok(())
}

#[tokio::test]
async fn member_store_survives_process_restart() -> Test {
    if let Some(path) = std::env::var_os(CHILD) {
        return second(PathBuf::from(path)).await;
    }
    let path = std::env::temp_dir().join(format!("team-restart-{}.json", std::process::id()));
    File::create_new(&path)?.write_all(b"{}")?;
    let writer = open(path.clone())?;
    writer
        .consolidate_memory(|_| async { Ok(ManagedMemoryNote::new(ManagedMemoryKind::Fact, "ready")) })
        .await?;
    writer.run("Post the result.").await?;
    writer.close().await?;
    drop(writer);
    let child = Command::new(std::env::current_exe()?)
        .args(["--exact", "restart::member_store_survives_process_restart"])
        .env(CHILD, &path)
        .output()?;
    assert!(child.status.success(), "{}", String::from_utf8_lossy(&child.stdout));
    let reader = open(path.clone())?;
    let post = reader.message_board().read_post("lead", ReadPost::new("p2")).await?;
    assert_eq!(post.thread_id, "p1");
    assert_eq!(post.text, "confirmed");
    reader.close().await?;
    std::fs::remove_file(path)?;
    Ok(())
}
