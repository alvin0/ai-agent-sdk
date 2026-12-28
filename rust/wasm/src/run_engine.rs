mod call_config;
mod lifecycle;
mod observation;
mod programs;
mod shared_history;
pub(crate) use shared_history::ModelBody;
mod shared_memory;
mod team_catalog;

use ai_agent_sdk_core::run_engine::{JsonHistory, JsonRun, JsonSession, MemberSession, RunEvents, SharedTeam};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct AgentRunEngine(JsonRun);

#[wasm_bindgen]
impl AgentRunEngine {
    #[wasm_bindgen(constructor)]
    pub fn new(config: &str) -> Result<AgentRunEngine, JsError> {
        crate::heap::prepare(config.len());
        Ok(Self(JsonRun::new(config).map_err(error)?))
    }

    pub fn start(&mut self) -> Result<String, JsError> {
        self.0.start().map_err(error)
    }

    pub fn resume(&mut self, completions: &str) -> Result<String, JsError> {
        self.0.resume(completions).map_err(error)
    }

    pub fn abort(&mut self) -> Result<String, JsError> {
        self.0.abort().map_err(error)
    }
}

fn error(error: impl std::fmt::Display) -> JsError {
    JsError::new(&error.to_string())
}

#[wasm_bindgen]
pub struct AgentSessionEngine(Option<JsonSession>, Option<JsonHistory>, bool);

impl AgentSessionEngine {
    fn live(&self) -> Result<&JsonSession, JsError> {
        self.0.as_ref().ok_or_else(|| error("Closed agent session"))
    }

    fn live_mut(&mut self) -> Result<&mut JsonSession, JsError> {
        self.0.as_mut().ok_or_else(|| error("Closed agent session"))
    }
}

#[wasm_bindgen]
impl AgentSessionEngine {
    #[wasm_bindgen(js_name = "historyView")]
    pub fn history_view(&self, input: &str) -> Result<String, JsError> {
        self.live()?.history_view(input).map_err(error)
    }

    #[wasm_bindgen(js_name = "historyAppend")]
    pub fn history_append(&mut self, input: &str) -> Result<String, JsError> {
        self.live_mut()?.history_append(input).map_err(error)
    }

    #[wasm_bindgen(js_name = "historyGeneration")]
    pub fn history_generation(&self) -> u32 {
        self.0.as_ref().map_or(0, JsonSession::history_generation)
    }

    #[wasm_bindgen(constructor)]
    pub fn new(config: Option<String>) -> Result<AgentSessionEngine, JsError> {
        crate::heap::prepare(config.as_ref().map_or(0, String::len));
        let session = config.as_deref().map(JsonSession::new).transpose().map_err(error)?;
        Ok(Self(session, None, config.is_none()))
    }

    pub fn start(&mut self, input: &str) -> Result<String, JsError> {
        crate::heap::prepare(input.len());
        self.with_journal(|session| session.start(input))
    }

    #[wasm_bindgen(js_name = canCompact)]
    pub fn can_compact(&mut self) -> Result<bool, JsError> {
        if self.0.is_none() {
            return Ok(false);
        }
        self.with_compaction(|session| Ok(session.can_compact()))
    }

    #[wasm_bindgen(js_name = selectCompaction)]
    pub fn select_compaction(&mut self, input: &str) -> Result<String, JsError> {
        self.with_compaction(|session| session.select_host_compaction(input))
    }

    #[wasm_bindgen(js_name = commitCompaction)]
    pub fn commit_compaction(&mut self, input: &str) -> Result<String, JsError> {
        self.with_compaction(|session| session.commit_host_compaction(input))
    }

    pub fn resume(&mut self, input: &str, waiting: Option<bool>) -> Result<String, JsError> {
        self.with_journal(|session| session.resume_stream(input, waiting.unwrap_or(false)))
    }

    pub fn abort(&mut self, input: &str) -> Result<String, JsError> {
        self.with_journal(|session| session.abort(input))
    }

    pub fn snapshot(&self) -> Result<String, JsError> {
        self.live()?.snapshot().map_err(error)
    }

    #[wasm_bindgen(js_name = hasUnansweredInput)]
    pub fn has_unanswered_input(&mut self) -> Result<bool, JsError> {
        if self.0.is_none() {
            return Ok(false);
        }
        self.with_journal(|session| Ok(session.has_unanswered_input()))
    }

    pub fn inject(&mut self, input: &str) -> Result<u32, JsError> {
        self.with_journal(|session| session.inject(input))
    }

    #[wasm_bindgen(js_name = checkpoint)]
    pub fn checkpoint(&mut self) -> Result<String, JsError> {
        self.with_journal(|session| session.checkpoint())
    }

    #[wasm_bindgen(js_name = closedCheckpoint)]
    pub fn closed_checkpoint(&mut self) -> Result<String, JsError> {
        let checkpoint = self.with_journal(|session| session.closed_checkpoint())?;
        self.0 = None;
        self.1 = None;
        Ok(checkpoint)
    }

    #[wasm_bindgen(js_name = memorySnapshot)]
    pub fn memory_snapshot(&self) -> Result<String, JsError> {
        self.live()?.memory_snapshot().map_err(error)
    }

    #[wasm_bindgen(js_name = memoryRemember)]
    pub fn memory_remember(&mut self, input: &str) -> Result<String, JsError> {
        self.live_mut()?.memory_remember(input).map_err(error)
    }

    #[wasm_bindgen(js_name = memoryForget)]
    pub fn memory_forget(&mut self, id: &str) -> Result<bool, JsError> {
        self.live_mut()?.memory_forget(id).map_err(error)
    }

    #[wasm_bindgen(js_name = memoryRender)]
    pub fn memory_render(&self, max_chars: f64) -> Result<String, JsError> {
        self.live()?.memory_render(max_chars).map_err(error)
    }

    #[wasm_bindgen(js_name = memoryCapture)]
    pub fn memory_capture(&mut self, input: &str) -> Result<String, JsError> {
        self.live_mut()?.memory_capture(input).map_err(error)
    }

    #[wasm_bindgen(js_name = memoryRewrite)]
    pub fn memory_rewrite(&mut self, input: &str) -> Result<(), JsError> {
        self.live_mut()?.memory_rewrite(input).map_err(error)
    }
}

#[wasm_bindgen]
pub struct RunEventsHandle(RunEvents);

#[wasm_bindgen]
impl RunEventsHandle {
    #[wasm_bindgen(constructor)]
    pub fn new(max_events: f64, max_bytes: f64) -> Result<RunEventsHandle, JsError> {
        Ok(Self(RunEvents::new(max_events, max_bytes).map_err(error)?))
    }

    pub fn take(&self) -> Result<String, JsError> {
        self.0.take().map_err(error)
    }

    pub fn close(&self, discard: bool) -> Result<(), JsError> {
        self.0.close(discard).map_err(error)
    }
}

#[wasm_bindgen]
pub struct TeamSessionEngine(SharedTeam);

#[wasm_bindgen]
impl TeamSessionEngine {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        crate::heap::prepare(0);
        Self(SharedTeam::default())
    }

    #[wasm_bindgen(js_name = configureManaged)]
    pub fn configure_managed(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.configure_managed(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = spawnLocal)]
    pub fn spawn_local(&self, input: &str) -> Result<String, JsError> {
        crate::heap::prepare(input.len());
        self.0.update(|team| team.spawn_local(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = timelineSnapshot)]
    pub fn timeline_snapshot(&self, input: &str) -> Result<String, JsError> {
        self.0.inspect(|team| team.timeline_snapshot(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = mailboxView)]
    pub fn mailbox_view(&self) -> Result<String, JsError> {
        self.0.inspect(|team| team.mailbox_view()).map_err(error)
    }

    #[wasm_bindgen(js_name = workerAt)]
    pub fn worker_at(&self, input: &str) -> Result<String, JsError> {
        self.0.inspect(|team| team.worker_at(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = admitWorker)]
    pub fn admit_worker(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.admit_worker(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = admit)]
    pub fn admit(&self, input: &str) -> Result<(), JsError> {
        self.0.update(|team| team.admit(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = apply)]
    pub fn apply(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.apply(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = workers)]
    pub fn workers(&self) -> Result<String, JsError> {
        self.0.inspect(|team| team.workers()).map_err(error)
    }

    #[wasm_bindgen(js_name = clear)]
    pub fn clear(&self) -> Result<(), JsError> {
        self.0.update(|team| team.clear()).map_err(error)
    }

    #[wasm_bindgen(js_name = finishDispose)]
    pub fn finish_dispose(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.finish_dispose(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = beginDispose)]
    pub fn begin_dispose(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.begin_dispose(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = beginCloseWorker)]
    pub fn begin_close_worker(&self, member: f64) -> Result<String, JsError> {
        self.0.update(|team| team.begin_close_worker(member)).map_err(error)
    }
    #[wasm_bindgen(js_name = closeWorker)]
    pub fn close_worker(&self, member: f64, stamp: String) -> Result<String, JsError> {
        self.0.update(|team| team.close_worker(member, &stamp)).map_err(error)
    }

    #[wasm_bindgen(js_name = readResult)]
    pub fn read_result(&self, member: f64, for_lead: bool) -> Result<String, JsError> {
        self.0.update(|team| team.read_result(member, for_lead)).map_err(error)
    }

    #[wasm_bindgen(js_name = inject)]
    pub fn inject(&self, member: f64, input: &str) -> Result<u32, JsError> {
        self.0.update(|team| team.inject(member, input)).map_err(error)
    }

    #[wasm_bindgen(js_name = snapshot)]
    pub fn snapshot(&self, member: f64) -> Result<String, JsError> {
        self.0.inspect(|team| team.snapshot(member)).map_err(error)
    }

    #[wasm_bindgen(js_name = checkpoint)]
    pub fn checkpoint(&self, member: f64) -> Result<String, JsError> {
        self.0.inspect(|team| team.checkpoint(member)).map_err(error)
    }

    #[wasm_bindgen(js_name = hasUnansweredInput)]
    pub fn has_unanswered_input(&self, member: f64) -> Result<bool, JsError> {
        self.0.inspect(|team| team.has_unanswered_input(member)).map_err(error)
    }

    #[wasm_bindgen(js_name = bindStream)]
    pub fn bind_stream(&self, member: f64, events: &RunEventsHandle) -> Result<(), JsError> {
        self.0.update(|team| team.bind_stream(member, &events.0)).map_err(error)
    }

    #[wasm_bindgen(js_name = remove)]
    pub fn remove(&self, member: f64) -> Result<(), JsError> {
        self.0.update(|team| team.remove(member)).map_err(error)
    }

    #[wasm_bindgen(js_name = member)]
    pub fn member(&self, id: f64) -> Result<TeamMemberSession, JsError> {
        self.0.member(id).map(TeamMemberSession).map_err(error)
    }
}

impl Default for TeamSessionEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
pub struct TeamMemberSession(MemberSession);

#[wasm_bindgen]
impl TeamMemberSession {
    #[wasm_bindgen(js_name = "historyView")]
    pub fn history_view(&self, input: &str) -> Result<String, JsError> {
        self.0.history_view(input).map_err(error)
    }

    #[wasm_bindgen(js_name = "historyAppend")]
    pub fn history_append(&self, input: &str) -> Result<String, JsError> {
        self.0.history_append(input).map_err(error)
    }

    #[wasm_bindgen(js_name = "historyGeneration")]
    pub fn history_generation(&self) -> Result<u32, JsError> {
        self.0.history_generation().map_err(error)
    }

    #[wasm_bindgen(js_name = snapshot)]
    pub fn snapshot(&self) -> Result<String, JsError> {
        self.0.snapshot().map_err(error)
    }

    #[wasm_bindgen(js_name = checkpoint)]
    pub fn checkpoint(&self) -> Result<String, JsError> {
        self.0.checkpoint().map_err(error)
    }

    #[wasm_bindgen(js_name = inject)]
    pub fn inject(&self, input: &str) -> Result<u32, JsError> {
        self.0.inject(input).map_err(error)
    }

    #[wasm_bindgen(js_name = hasUnansweredInput)]
    pub fn has_unanswered_input(&self) -> Result<bool, JsError> {
        self.0.has_unanswered_input().map_err(error)
    }

    #[wasm_bindgen(js_name = memorySnapshot)]
    pub fn memory_snapshot(&self) -> Result<String, JsError> {
        self.0.memory_snapshot().map_err(error)
    }

    #[wasm_bindgen(js_name = memoryRemember)]
    pub fn memory_remember(&self, input: &str) -> Result<String, JsError> {
        self.0.memory_remember(input).map_err(error)
    }

    #[wasm_bindgen(js_name = memoryForget)]
    pub fn memory_forget(&self, id: &str) -> Result<bool, JsError> {
        self.0.memory_forget(id).map_err(error)
    }

    #[wasm_bindgen(js_name = memoryRender)]
    pub fn memory_render(&self, max_chars: f64) -> Result<String, JsError> {
        self.0.memory_render(max_chars).map_err(error)
    }

    #[wasm_bindgen(js_name = memoryCapture)]
    pub fn memory_capture(&self, input: &str) -> Result<String, JsError> {
        self.0.memory_capture(input).map_err(error)
    }

    #[wasm_bindgen(js_name = memoryRewrite)]
    pub fn memory_rewrite(&self, input: &str) -> Result<(), JsError> {
        self.0.memory_rewrite(input).map_err(error)
    }

    #[wasm_bindgen(js_name = canCompact)]
    pub fn can_compact(&self) -> Result<bool, JsError> {
        self.0.can_compact().map_err(error)
    }

    #[wasm_bindgen(js_name = selectCompaction)]
    pub fn select_compaction(&self, input: &str) -> Result<String, JsError> {
        self.0.select_compaction(input).map_err(error)
    }

    #[wasm_bindgen(js_name = commitCompaction)]
    pub fn commit_compaction(&self, input: &str) -> Result<String, JsError> {
        self.0.commit_compaction(input).map_err(error)
    }
}
