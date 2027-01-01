//! Managed collaboration tasks recorded against TypeScript 0.1.19.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, Hook, HookData, HookEvent, ModelRequest, Team, model_stream,
    team::{CollaborationOptions, CreateCollaborationTask, Task, TeamOptions, UpdateCollaborationTask},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<Value>>>;

fn team(hooks: &Log) -> Test<Team> {
    let agent = Agent::builder("agent").model("offline", "gpt-6-luna").build()?;
    let session = || {
        agent.session().model_provider("offline", |_: ModelRequest| {
            model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
        })
    };
    let mut lead = session();
    for event in [HookEvent::TaskCreated, HookEvent::TaskCompleted] {
        let log = hooks.clone();
        lead = lead.lifecycle_hook(Hook::new(event), move |input| {
            let entry = match input.data() {
                HookData::TaskCreated { task, description } => {
                    json!(["TaskCreated", task.task_id, task.subject, description])
                }
                HookData::TaskCompleted { task } => {
                    json!(["TaskCompleted", task.task_id, task.subject, null])
                }
                _ => Value::Null,
            };
            if let Ok(mut log) = log.lock() {
                log.push(entry);
            }
            std::future::ready(Ok(Default::default()))
        });
    }
    Ok(Team::builder(lead, session())
        .lead_name("lead")
        .options(TeamOptions {
            collaboration: Some(CollaborationOptions {
                max_tasks: Some(2),
                ..Default::default()
            }),
            ..Default::default()
        })
        .open()?)
}

fn failure<T>(result: Result<T, Error>) -> Test<Value> {
    match result {
        Err(Error::Tool { code, message } | Error::Hook { code, message }) => {
            Ok(json!({"code":code,"message":message}))
        }
        Err(error) => Err(error.into()),
        Ok(_) => Err("unexpected task mutation".into()),
    }
}

#[tokio::test]
async fn independently_read_and_revise_tasks_as_lead_and_worker() -> Test {
    let log = Log::default();
    let team = team(&log)?;
    let worker = team
        .spawn(Task {
            name: "bob".into(),
            task: "start".into(),
            ..Default::default()
        })
        .await?;
    worker.result().await?;
    let board = team.board();
    let a = board
        .create("lead", CreateCollaborationTask::new("a", "Research").notes("important"))
        .await?;
    let b = board
        .create("lead", CreateCollaborationTask::new("b", "Edit").blocked_by(["a"]))
        .await?;
    let before = board.snapshot().await?;
    let full = failure(board.create("lead", CreateCollaborationTask::new("c", "Extra")).await)?;
    let claim = board.update("lead", UpdateCollaborationTask::claim("a", 1)).await?;
    let foreign = failure(board.update("bob", UpdateCollaborationTask::release("a", 2)).await)?;
    let stale = failure(board.update("lead", UpdateCollaborationTask::release("a", 1)).await)?;
    let complete = board
        .update("lead", UpdateCollaborationTask::complete("a", 2, "ok"))
        .await?;
    let ready = board.list().await?;
    let edits = [
        board.update("lead", UpdateCollaborationTask::reopen("a", 3)).await?,
        board
            .update("lead", UpdateCollaborationTask::annotate("a", 4, "new"))
            .await?,
        board.update("lead", UpdateCollaborationTask::claim("a", 5)).await?,
        board.update("lead", UpdateCollaborationTask::release("a", 6)).await?,
    ];
    let after = board.snapshot().await?;
    team.close().await?;
    let model = managed(false).await?;
    let stopped = managed(true).await?;
    let veto = vetoed().await?;
    let expected: Value = serde_json::from_str(include_str!("team_board_api.json"))?;
    let actual = json!({"reference":"TypeScript 0.1.19","model":model,"stopped":stopped,"veto":veto,
        "a":a,"b":b,"before":before,"full":full,"claim":claim,"foreign":foreign,"stale":stale,
        "complete":complete,"ready":ready,"edits":edits,"hooks":*log.lock().map_err(|_|"hooks")?,"after":after});
    for (key, value) in expected.as_object().ok_or("invalid recording")? {
        assert_eq!(actual.get(key), Some(value), "{key}");
    }
    Ok(())
}

fn model_call(step: usize) -> [Chunk; 2] {
    let (name, input) = match step {
        0 => ("task_create", json!({"id":"a","title":"Research","notes":"read"})),
        1 => ("task_update", json!({"id":"a","action":"claim","expectedRevision":1})),
        2 => (
            "task_update",
            json!({"id":"a","action":"complete","expectedRevision":2,"result":"done"}),
        ),
        _ => return [Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)],
    };
    [
        Chunk::tool_call(0, format!("t{step}"), name, input),
        Chunk::Finish(Finish::ToolCalls),
    ]
}

async fn managed(stop: bool) -> Test<Value> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    let agent = Agent::builder("lead").model("offline", "gpt-6-luna").build()?;
    let mut lead = agent.session().model_provider("offline", move |_: ModelRequest| {
        model_stream(model_call(count.fetch_add(1, Ordering::SeqCst)))
    });
    let log = Log::default();
    for event in [HookEvent::TaskCreated, HookEvent::TaskCompleted] {
        let hooks = log.clone();
        lead = lead.lifecycle_hook(Hook::new(event), move |input| {
            let (name, task, description) = match input.data() {
                HookData::TaskCreated { task, description } => ("TaskCreated", task, description.clone()),
                HookData::TaskCompleted { task } => ("TaskCompleted", task, None),
                _ => return std::future::ready(Err(Error::host("wrong task event"))),
            };
            if let Ok(mut log) = hooks.lock() {
                log.push(json!([
                    name,
                    task.task_id,
                    task.subject,
                    description,
                    task.assignee,
                    input.turn,
                    input.step,
                    input.run_id.is_some()
                ]));
            }
            let output = ai_agent_sdk::HookOutput::default();
            std::future::ready(Ok(if stop { output.stop("stop now") } else { output }))
        });
    }
    let team = Team::from_lead(lead)
        .options(TeamOptions {
            collaboration: Some(CollaborationOptions::default()),
            progressive_tool_disclosure: Some(false),
            ..Default::default()
        })
        .open()?;
    let result = match team.run("work").await {
        Ok(reply) => json!(reply.tool_calls),
        Err(Error::Hook { code, message }) => json!({"code":code,"message":message}),
        Err(e) => return Err(e.into()),
    };
    let snapshot = team.board().snapshot().await?;
    team.close().await?;
    let actual = json!({"result":result,"hooks":*log.lock().map_err(|_|"hooks")?,
        "requests":requests.load(Ordering::SeqCst),"snapshot":snapshot});
    Ok(actual)
}

async fn vetoed() -> Test<Value> {
    let agent = Agent::builder("lead").model("offline", "gpt-6-luna").build()?;
    let lead = agent
        .session()
        .model_provider("offline", |_: ModelRequest| model_stream(model_call(4)))
        .lifecycle_hook(Hook::new(HookEvent::TaskCompleted), |_| {
            std::future::ready(Ok(ai_agent_sdk::HookOutput::default().block("review first")))
        });
    let team = Team::from_lead(lead)
        .options(TeamOptions {
            collaboration: Some(CollaborationOptions::default()),
            ..Default::default()
        })
        .open()?;
    let board = team.board();
    board.create("lead", CreateCollaborationTask::new("a", "Check")).await?;
    board.update("lead", UpdateCollaborationTask::claim("a", 1)).await?;
    let blocked = failure(
        board
            .update("lead", UpdateCollaborationTask::complete("a", 2, ""))
            .await,
    )?;
    let remaining = board.list().await?;
    team.close().await?;
    Ok(json!({"blocked":blocked,"remaining":remaining}))
}

async fn hold_task(
    input: ai_agent_sdk::HookInput,
    ready: Arc<tokio::sync::Notify>,
) -> Result<ai_agent_sdk::HookOutput, Error> {
    if matches!(input.data(), HookData::TaskCreated { task, .. } if task.subject == "uncommitted") {
        ready.notify_one();
        std::future::pending::<()>().await;
    }
    Ok(Default::default())
}

#[tokio::test]
async fn dropped_writer_cannot_publish_or_block_the_next_mutation() -> Test {
    use tokio::{
        sync::Notify,
        time::{Duration, timeout},
    };
    let started = Arc::new(Notify::new());
    let hook = started.clone();
    let lead = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .build()?
        .session()
        .model_provider("offline", |_: ModelRequest| model_stream(model_call(4)))
        .lifecycle_hook(Hook::new(HookEvent::TaskCreated), move |input| {
            hold_task(input, hook.clone())
        });
    let team = Team::from_lead(lead)
        .options(TeamOptions {
            collaboration: Some(CollaborationOptions::default()),
            ..Default::default()
        })
        .open()?;
    let board = team.board();
    let wait = Duration::from_secs(2);
    {
        let change = board.create("lead", CreateCollaborationTask::new("draft", "uncommitted"));
        tokio::pin!(change);
        tokio::select! {
            settled=&mut change=>return Err(format!("early settlement {settled:?}").into()),
            signal=timeout(wait,started.notified())=>signal?,
        }
        assert!(timeout(wait, board.snapshot()).await??.tasks.is_empty());
    }
    let created = timeout(
        wait,
        board.create("lead", CreateCollaborationTask::new("draft", "final")),
    )
    .await??;
    assert_eq!(created.revision, 1);
    let filtered = board
        .list_matching(&ai_agent_sdk::team::TaskFilter {
            ids: Some(vec!["draft".into()]),
            status: Some(ai_agent_sdk::team::CollaborationTaskStatus::Pending),
        })
        .await?;
    assert_eq!(filtered.first().ok_or("no task")?.title, "final");
    team.close().await?;
    Ok(())
}

#[tokio::test]
async fn collaboration_rejects_an_unknown_author_before_creating_a_task() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("team_board_errors.json"))?;
    let team = team(&Log::default())?;
    let result = team
        .board()
        .create("x", CreateCollaborationTask::new("one", "one"))
        .await;
    team.close().await?;
    let Err(Error::Host { message }) = result else {
        return Err("expected unknown actor refusal".into());
    };
    assert_eq!(fixture.get("fault"), Some(&Value::String(format!("Error: {message}"))));
    Ok(())
}
