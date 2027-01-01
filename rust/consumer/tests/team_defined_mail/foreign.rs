//! The team owns scheduling, the application owns the actual session and answers.
use super::*;
use ai_agent_sdk::{
    Cancel,
    team::{AgentMemberOutcome, PortFuture, SessionDefinition, TeamInput, TeamInvocation, TeamSessionPort},
};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use tokio::sync::Notify;

#[derive(Default)]
struct Activity {
    unanswered: AtomicBool,
    running: AtomicBool,
    count: AtomicU32,
    entered: Notify,
    idle: Notify,
}

struct Foreign {
    definition: SessionDefinition,
    conversation: String,
    activity: Activity,
    log: Arc<Mutex<Vec<String>>>,
}

impl Foreign {
    fn open(id: &str, log: Arc<Mutex<Vec<String>>>) -> Arc<Self> {
        Arc::new(Self {
            definition: SessionDefinition::new(id),
            conversation: format!("{id}-chat"),
            activity: Activity::default(),
            log,
        })
    }

    fn push(&self, item: &str) -> u32 {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        log.push(item.to_owned());
        u32::try_from(log.len()).unwrap_or_default()
    }
}

impl TeamSessionPort for Foreign {
    fn definition(&self) -> &SessionDefinition {
        &self.definition
    }

    fn conversation_id(&self) -> &str {
        &self.conversation
    }

    fn is_running(&self) -> Result<bool, Error> {
        Ok(self.activity.running.load(Ordering::SeqCst))
    }

    fn inject(&self, input: TeamInput) -> PortFuture<'_, u32> {
        Box::pin(async move {
            let TeamInput::Mail(message) = input else {
                return Err(Error::host("unexpected user input"));
            };
            assert_eq!(
                message
                    .extra
                    .get("source")
                    .and_then(|s| s.get("kind"))
                    .and_then(Value::as_str),
                Some("agent-message")
            );
            self.activity.unanswered.store(true, Ordering::SeqCst);
            Ok(self.push("inject agent-message"))
        })
    }

    fn when_idle(&self, signal: Cancel) -> PortFuture<'_, ()> {
        Box::pin(async move {
            let done = self.activity.idle.notified();
            if self.is_running()? {
                tokio::select! {
                    ()=done=>{},
                    _=signal.cancelled()=>return Err(Error::host("wait interrupted")),
                }
            }
            Ok(())
        })
    }

    fn has_unanswered_input(&self) -> PortFuture<'_, bool> {
        Box::pin(async move { Ok(self.activity.unanswered.load(Ordering::SeqCst)) })
    }

    fn run_pending(&self, call: TeamInvocation) -> PortFuture<'_, AgentMemberOutcome> {
        Box::pin(async move {
            self.push("run");
            self.activity.running.store(true, Ordering::SeqCst);
            if self.activity.count.fetch_add(1, Ordering::SeqCst) == 1 {
                self.activity.entered.notify_one();
                call.signal().cancelled().await;
                self.push("aborted");
            }
            self.activity.unanswered.store(false, Ordering::SeqCst);
            self.activity.running.store(false, Ordering::SeqCst);
            self.activity.idle.notify_waiters();
            Ok(AgentMemberOutcome::completed("checked"))
        })
    }
}

#[tokio::test]
async fn wake_foreign_session_and_cancel_pending_input_on_close() -> Test {
    let team = AgentTeam::new("desk")?;
    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let peer = Foreign::open("peer", log.clone());
    team.attach(Foreign::open("lead", log.clone())).await?;
    team.attach(peer.clone()).await?;
    team.send_message("lead", "peer", "read").await?;
    team.followup("lead", "peer", "check").await?;
    team.when_idle("peer").await?;
    peer.push("idle");
    team.followup("lead", "peer", "again").await?;
    tokio::time::timeout(std::time::Duration::from_secs(2), peer.activity.entered.notified()).await?;
    let busy = match team.detach("peer").await {
        Ok(_) => String::new(),
        Err(Error::Tool { message, .. } | Error::Config { message }) => message,
        Err(other) => other.to_string(),
    };
    team.close().await?;
    let expected: Value = serde_json::from_str(include_str!("../team_foreign_session.json"))?;
    let actual = json!({"log":*log.lock().unwrap_or_else(|e|e.into_inner()),"busy":busy,"running":peer.is_running()?});
    assert_eq!(actual, expected);
    Ok(())
}
