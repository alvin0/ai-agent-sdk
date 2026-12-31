//! Message boards arrived after 0.1.19. Compare with the native package named in the recording.
use super::*;
use ai_agent_sdk::team::{
    BoardPost, BoardSubscription, Delivery, ListPosts, ManagedBoardChannel, ManagedMessageBoardOptions, ReadPost,
};

fn channels() -> ManagedMessageBoardOptions {
    ManagedMessageBoardOptions::new([
        ManagedBoardChannel::new("private").read(["/root"]),
        ManagedBoardChannel::new("dev").post(["/root"]).reply(["/root/bob"]),
    ])
}

fn open(journal: &Journal, id: &str, requirement: &str) -> Test<Team> {
    let agent = Agent::builder("lead").model("offline", "gpt-6-luna").build()?;
    let data = journal.clone();
    let lead = agent.session().model_provider("offline", move |_: ModelRequest| {
        if let Ok(mut data) = data.lock() {
            data.projected.push("request".into());
        }
        model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
    });
    let binding = TeamStoreOptions::new("tenant", "facts");
    let binding = if requirement == "required" {
        binding
    } else {
        binding.best_effort()
    };
    Ok(Team::from_lead(lead)
        .id(id)
        .lead_name("lead")
        .options(TeamOptions {
            message_board: Some(channels()),
            ..Default::default()
        })
        .message_board_store(binding, journal.clone())
        .open()?)
}

fn outcome<T: serde::Serialize>(operation: Result<T, Error>) -> Test<Value> {
    match operation {
        Ok(value) => Ok(json!(value)),
        Err(Error::Tool { code, message }) => Ok(json!({"code":code,"message":message})),
        Err(other) => Err(other.into()),
    }
}
fn body() -> BoardPost {
    BoardPost::new("dev", "x", "first 📝 post")
}
fn next() -> BoardPost {
    BoardPost::new("dev", "y", "next")
}
fn reference() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("../team_channels.json"))?)
}

async fn notices(team: &Team) -> Vec<Value> {
    team.messages()
        .await
        .into_iter()
        .filter(|m| json!(m.content).to_string().contains("Use read_post"))
        .map(|m| {
            assert_eq!(m.delivery, Delivery::Quiet);
            json!([m.sender, m.target, "quiet"])
        })
        .collect()
}

#[tokio::test]
async fn posts_subscriptions_and_acl_survive_restart_without_replaying_mail() -> Test {
    let journal = Journal::default();
    let first = open(&journal, "red", "required")?;
    let stale = open(&journal, "red", "required")?;
    let other = open(&journal, "blue", "required")?;
    stale.message_board().list_channels("lead").await?;
    first
        .spawn(Task {
            name: "bob".into(),
            task: "review".into(),
            ..Default::default()
        })
        .await?
        .result()
        .await?;
    let before = journal.lock()?.projected.len();
    let board = first.message_board();
    let channels = board.list_channels("bob").await?;
    let hidden = board
        .post(
            "lead",
            BoardPost::new("private", "h", "first 📝 post").mentions(["/root/bob"]),
        )
        .await?;
    let denied = [
        outcome(board.read_post("bob", ReadPost::new("p1")).await)?,
        outcome(board.post("bob", body()).await)?,
    ];
    let watch = board.subscribe("bob", BoardSubscription::new("dev", "s", true)).await?;
    let root = board.post("lead", body()).await?;
    let replay = board.post("lead", body()).await?;
    let collision = outcome(board.append("lead", body()).await)?;
    let silent = board.append("lead", next()).await?;
    let reply = board
        .post("bob", BoardPost::new("dev", "x", "reply").thread("p2"))
        .await?;
    let page = board.list_posts("lead", ListPosts::new("dev").limit(1)).await?;
    let conflict = outcome(stale.message_board().post("lead", next()).await)?;
    let isolated = other.message_board().post("lead", next()).await?;
    let wake = journal.lock()?.projected.len() - before;
    let mail = notices(&first).await;
    first.close().await?;
    let restored = open(&journal, "red", "required")?;
    let board = restored.message_board();
    let mut text = json!(board.read_post("lead", ReadPost::new("p2").offset(6).limit(2)).await?);
    let at = text.as_object_mut().ok_or("page")?.remove("at").ok_or("timestamp")?;
    assert!(at.is_string());
    let replies = board.list_posts("lead", ListPosts::new("dev").thread("p2")).await?;
    let old = board.post("lead", body()).await?;
    assert!(notices(&restored).await.is_empty());
    let actual = json!({"calls":journal.lock()?.calls,"channels":channels,"hidden":hidden,"denied":denied,
        "watch":watch,"root":root,"replay":replay,"collision":collision,"silent":silent,"reply":reply,
        "page":page,"conflict":conflict,"isolated":isolated,"wake":wake,"mail":mail,"text":text,
        "replies":replies,"old":old});
    assert_eq!(reference()?.get("board"), Some(&actual));
    restored.close().await?;
    stale.close().await?;
    other.close().await?;
    Ok(())
}

#[tokio::test]
async fn mandatory_writes_never_publish_a_rejected_post() -> Test {
    let mut errors = Vec::new();
    for fault in ["load", "save", "stale"] {
        for requirement in ["required", "best-effort"] {
            let journal = Journal::faulty(fault);
            let team = open(&journal, "red", requirement)?;
            let board = team.message_board();
            let results = [
                outcome(board.post("lead", body()).await)?,
                outcome(board.post("lead", next()).await)?,
            ];
            let mail = notices(&team).await;
            errors.push(
                json!({"fault":fault,"requirement":requirement,"calls":journal.lock()?.calls,
                "results":results,"mail":mail}),
            );
            team.close().await?;
        }
    }
    assert_eq!(reference()?.get("errors"), Some(&json!(errors)));
    Ok(())
}

#[tokio::test]
async fn close_releases_blocked_board_operations() -> Test {
    let mut close = vec![];
    for fault in ["hang-load", "hang-save"] {
        let journal = Journal::faulty(fault);
        let team = open(&journal, "red", "required")?;
        let board = team.message_board();
        let stop = async {
            journal.entered.notified().await;
            team.close().await
        };
        let (posted, closed) = timeout(Duration::from_secs(2), async {
            tokio::join!(board.post("lead", body()), stop)
        })
        .await?;
        closed?;
        let result = outcome(posted)?;
        close.push(json!({"fault":fault,"calls":journal.lock()?.calls,"result":result,
            "aborted":journal.dropped.load(Ordering::SeqCst)}));
    }
    assert_eq!(reference()?.get("close"), Some(&json!(close)));
    Ok(())
}

#[tokio::test]
async fn oversized_messages_and_invalid_ranges_never_enter_the_journal() -> Test {
    let journal = Journal::default();
    let team = open(&journal, "red", "required")?;
    let board = team.message_board();
    let large = BoardPost::new("dev", "x", "a".repeat(65_537));
    assert!(matches!(board.post("lead",large).await,Err(Error::Tool{code,..}) if code=="TEAM_BOARD_FAILED"));
    assert_eq!(journal.lock()?.calls.len(), 1);
    let posted = board.post("lead", body()).await?;
    assert_eq!(posted.post_id, "p1");
    assert!(board.read_post("lead", ReadPost::new("p1").offset(100)).await.is_err());
    assert!(board.list_posts("lead", ListPosts::new("dev").limit(51)).await.is_err());
    assert_eq!(journal.lock()?.calls.len(), 2);
    team.close().await?;
    Ok(())
}
