mod call_config;
mod disposal;
mod lifecycle;
mod observation;
mod programs;
mod team_catalog;
pub use call_config::{call_config_projection, transport_attempt};
mod shared_history;
pub(crate) use shared_history::ModelBody;
pub use shared_history::history_admission;
mod shared_memory;

use crate::binding_error;
use ai_agent_sdk_core::run_engine::{JsonHistory, JsonRun, JsonSession, MemberSession, RunEvents, SharedTeam};
use napi::Result;
use napi_derive::napi;

#[napi]
pub struct AgentRunEngine(JsonRun);

#[napi]
impl AgentRunEngine {
    #[napi(constructor)]
    pub fn new(config: String) -> Result<Self> {
        Ok(Self(JsonRun::new(&config).map_err(binding_error)?))
    }

    #[napi]
    pub fn start(&mut self) -> Result<String> {
        self.0.start().map_err(binding_error)
    }

    #[napi]
    pub fn resume(&mut self, completions: String) -> Result<String> {
        self.0.resume(&completions).map_err(binding_error)
    }

    #[napi]
    pub fn abort(&mut self) -> Result<String> {
        self.0.abort().map_err(binding_error)
    }
}

#[napi]
pub struct AgentSessionEngine(Option<JsonSession>, Option<JsonHistory>, bool);

#[napi]
impl AgentSessionEngine {
    #[napi(constructor)]
    pub fn new(config: Option<String>) -> Result<Self> {
        let session = config
            .as_deref()
            .map(JsonSession::new)
            .transpose()
            .map_err(binding_error)?;
        Ok(Self(session, None, config.is_none()))
    }

    #[napi]
    pub fn start(&mut self, input: String) -> Result<String> {
        self.with_journal(|session| session.start(&input))
    }

    #[napi]
    pub fn start_stream(&mut self, input: String, events: &RunEventsHandle) -> Result<String> {
        self.with_journal(|session| session.start_stream(&input, &events.0))
    }

    #[napi]
    pub fn resume(&mut self, input: String, waiting: Option<bool>) -> Result<String> {
        self.with_journal(|session| session.resume_stream(&input, waiting.unwrap_or(false)))
    }

    #[napi]
    pub fn abort(&mut self, input: String) -> Result<String> {
        self.with_journal(|session| session.abort(&input))
    }

    #[napi]
    pub fn can_compact(&mut self) -> Result<bool> {
        self.with_compaction(|session| Ok(session.can_compact()))
    }

    #[napi]
    pub fn select_compaction(&mut self, input: String) -> Result<String> {
        self.with_compaction(|session| session.select_host_compaction(&input))
    }

    #[napi]
    pub fn commit_compaction(&mut self, input: String) -> Result<String> {
        self.with_compaction(|session| session.commit_host_compaction(&input))
    }

    #[napi]
    pub fn snapshot(&self) -> Result<String> {
        self.live()?.snapshot().map_err(binding_error)
    }

    #[napi]
    pub fn has_unanswered_input(&mut self) -> Result<bool> {
        self.with_journal(|session| Ok(session.has_unanswered_input()))
    }

    #[napi]
    pub fn inject(&mut self, input: String) -> Result<u32> {
        self.with_journal(|session| session.inject(&input))
    }

    #[napi]
    pub fn checkpoint(&mut self) -> Result<String> {
        self.with_journal(|session| session.checkpoint())
    }

    #[napi]
    pub fn memory_snapshot(&self) -> Result<String> {
        self.live()?.memory_snapshot().map_err(binding_error)
    }

    #[napi]
    pub fn memory_remember(&mut self, input: String) -> Result<String> {
        self.live_mut()?.memory_remember(&input).map_err(binding_error)
    }

    #[napi]
    pub fn memory_forget(&mut self, id: String) -> Result<bool> {
        self.live_mut()?.memory_forget(&id).map_err(binding_error)
    }

    #[napi]
    pub fn memory_render(&self, max_chars: f64) -> Result<String> {
        self.live()?.memory_render(max_chars).map_err(binding_error)
    }

    #[napi]
    pub fn memory_capture(&mut self, input: String) -> Result<String> {
        self.live_mut()?.memory_capture(&input).map_err(binding_error)
    }

    #[napi]
    pub fn memory_rewrite(&mut self, input: String) -> Result<()> {
        self.live_mut()?.memory_rewrite(&input).map_err(binding_error)
    }
}

#[napi]
pub struct RunEventsHandle(RunEvents);

#[napi]
impl RunEventsHandle {
    #[napi(constructor)]
    pub fn new(max_events: f64, max_bytes: f64) -> Result<Self> {
        Ok(Self(RunEvents::new(max_events, max_bytes).map_err(binding_error)?))
    }

    #[napi]
    pub fn take(&self) -> Result<String> {
        self.0.take().map_err(binding_error)
    }

    #[napi]
    pub fn close(&self, discard: bool) -> Result<()> {
        self.0.close(discard).map_err(binding_error)
    }
}

#[napi]
pub struct TeamSessionEngine(SharedTeam);

#[napi]
impl TeamSessionEngine {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self(SharedTeam::default())
    }

    #[napi]
    pub fn configure_managed(&self, input: String) -> Result<String> {
        self.0
            .update(|team| team.configure_managed(&input))
            .map_err(binding_error)
    }

    #[napi]
    pub fn spawn_local(&self, input: String) -> Result<String> {
        self.0.update(|team| team.spawn_local(&input)).map_err(binding_error)
    }

    #[napi]
    pub fn timeline_snapshot(&self, input: String) -> Result<String> {
        self.0
            .inspect(|team| team.timeline_snapshot(&input))
            .map_err(binding_error)
    }

    #[napi]
    pub fn mailbox_view(&self) -> Result<String> {
        self.0.inspect(|team| team.mailbox_view()).map_err(binding_error)
    }

    #[napi]
    pub fn worker_at(&self, input: String) -> Result<String> {
        self.0.inspect(|team| team.worker_at(&input)).map_err(binding_error)
    }

    #[napi]
    pub fn admit_worker(&self, input: String) -> Result<String> {
        self.0.update(|team| team.admit_worker(&input)).map_err(binding_error)
    }

    #[napi]
    pub fn admit(&self, input: String) -> Result<()> {
        self.0.update(|team| team.admit(&input)).map_err(binding_error)
    }

    #[napi]
    pub fn apply(&self, input: String) -> Result<String> {
        self.0.update(|team| team.apply(&input)).map_err(binding_error)
    }

    #[napi]
    pub fn workers(&self) -> Result<String> {
        self.0.inspect(|team| team.workers()).map_err(binding_error)
    }

    #[napi]
    pub fn clear(&self) -> Result<()> {
        self.0.update(|team| team.clear()).map_err(binding_error)
    }

    #[napi]
    pub fn finish_dispose(&self, input: String) -> Result<String> {
        self.0.update(|team| team.finish_dispose(&input)).map_err(binding_error)
    }

    #[napi]
    pub fn begin_dispose(&self, input: String) -> Result<String> {
        self.0.update(|team| team.begin_dispose(&input)).map_err(binding_error)
    }

    #[napi]
    pub fn begin_close_worker(&self, member: f64) -> Result<String> {
        self.0
            .update(|team| team.begin_close_worker(member))
            .map_err(binding_error)
    }

    #[napi]
    pub fn close_worker(&self, member: f64, stamp: String) -> Result<String> {
        self.0
            .update(|team| team.close_worker(member, &stamp))
            .map_err(binding_error)
    }

    #[napi]
    pub fn read_result(&self, member: f64, for_lead: bool) -> Result<String> {
        self.0
            .update(|team| team.read_result(member, for_lead))
            .map_err(binding_error)
    }

    #[napi]
    pub fn inject(&self, member: f64, input: String) -> Result<u32> {
        self.0.update(|team| team.inject(member, &input)).map_err(binding_error)
    }

    #[napi]
    pub fn snapshot(&self, member: f64) -> Result<String> {
        self.0.inspect(|team| team.snapshot(member)).map_err(binding_error)
    }

    #[napi]
    pub fn checkpoint(&self, member: f64) -> Result<String> {
        self.0.inspect(|team| team.checkpoint(member)).map_err(binding_error)
    }

    #[napi]
    pub fn has_unanswered_input(&self, member: f64) -> Result<bool> {
        self.0
            .inspect(|team| team.has_unanswered_input(member))
            .map_err(binding_error)
    }

    #[napi]
    pub fn bind_stream(&self, member: f64, events: &RunEventsHandle) -> Result<()> {
        self.0
            .update(|team| team.bind_stream(member, &events.0))
            .map_err(binding_error)
    }

    #[napi]
    pub fn remove(&self, member: f64) -> Result<()> {
        self.0.update(|team| team.remove(member)).map_err(binding_error)
    }

    #[napi]
    pub fn member(&self, id: f64) -> Result<TeamMemberSession> {
        self.0.member(id).map(TeamMemberSession).map_err(binding_error)
    }
}

impl Default for TeamSessionEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[napi]
pub struct TeamMemberSession(MemberSession);

#[napi]
impl TeamMemberSession {
    #[napi]
    pub fn history_view(&self, input: String) -> Result<String> {
        self.0.history_view(&input).map_err(binding_error)
    }

    #[napi]
    pub fn history_append(&self, input: String) -> Result<String> {
        self.0.history_append(&input).map_err(binding_error)
    }

    #[napi]
    pub fn history_generation(&self) -> Result<u32> {
        self.0.history_generation().map_err(binding_error)
    }

    #[napi]
    pub fn snapshot(&self) -> Result<String> {
        self.0.snapshot().map_err(binding_error)
    }

    #[napi]
    pub fn checkpoint(&self) -> Result<String> {
        self.0.checkpoint().map_err(binding_error)
    }

    #[napi]
    pub fn inject(&self, input: String) -> Result<u32> {
        self.0.inject(&input).map_err(binding_error)
    }

    #[napi]
    pub fn has_unanswered_input(&self) -> Result<bool> {
        self.0.has_unanswered_input().map_err(binding_error)
    }

    #[napi]
    pub fn memory_snapshot(&self) -> Result<String> {
        self.0.memory_snapshot().map_err(binding_error)
    }

    #[napi]
    pub fn memory_remember(&self, input: String) -> Result<String> {
        self.0.memory_remember(&input).map_err(binding_error)
    }

    #[napi]
    pub fn memory_forget(&self, id: String) -> Result<bool> {
        self.0.memory_forget(&id).map_err(binding_error)
    }

    #[napi]
    pub fn memory_render(&self, max_chars: f64) -> Result<String> {
        self.0.memory_render(max_chars).map_err(binding_error)
    }

    #[napi]
    pub fn memory_capture(&self, input: String) -> Result<String> {
        self.0.memory_capture(&input).map_err(binding_error)
    }

    #[napi]
    pub fn memory_rewrite(&self, input: String) -> Result<()> {
        self.0.memory_rewrite(&input).map_err(binding_error)
    }

    #[napi]
    pub fn can_compact(&self) -> Result<bool> {
        self.0.can_compact().map_err(binding_error)
    }

    #[napi]
    pub fn select_compaction(&self, input: String) -> Result<String> {
        self.0.select_compaction(&input).map_err(binding_error)
    }

    #[napi]
    pub fn commit_compaction(&self, input: String) -> Result<String> {
        self.0.commit_compaction(&input).map_err(binding_error)
    }
}
