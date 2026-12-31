//! Managed team policies used by both explicit and model-initiated delegation.
use crate::team::managed_prompt;
use std::collections::BTreeSet;

/// Named worker policy. No restriction on template tools by default.
pub type WorkerRole = super::super::roles::Definition;
/// Memory setting on a named role. Enabled when omitted.
pub type RoleMemory = super::super::roles::Mode;
/// Default is a fresh worker session.
pub type SpawnContext = crate::run_engine::session::managed_request::Context;
/// Default is proactive delegation.
pub type DelegationMode = managed_prompt::Delegation;
/// Default is reporting only.
pub type WorkerTeamTools = managed_prompt::Tools;

/// Defaults to lean instructions and team controls.
pub type ModelToolSurface = crate::team::managed_catalog::Surface;
/// Defaults to rejecting overlapping writes.
pub type WriteScopePolicy = crate::run_engine::session::managed_members::ScopePolicy;

/// Release a worker even without a final receipt after 30 seconds by default.
pub const DEFAULT_WORKER_CLOSE_TIMEOUT_MS: u32 = 30_000;

/// Policy for a lead and its worker template.
#[derive(Clone, Debug, Default)]
pub struct TeamOptions {
    /// Nested control plane depth for the spawn limit, zero by default.
    pub depth: Option<u32>,
    /// Team ancestry in observations, zero by default and independent of managed spawn depth.
    pub team_depth: Option<u32>,
    /// Parent team id for a nested team. Absent by default.
    pub parent_team_id: Option<String>,
    /// Description of the lead for the team roster, absent by default.
    pub lead_description: Option<String>,
    /// Wake the lead on worker settlement unless explicitly disabled.
    pub auto_lead_coordination: Option<bool>,
    /// Permit the model to cancel a running worker unless explicitly disabled.
    pub allow_model_worker_cancellation: Option<bool>,
    /// Bound on cancelling one member or draining the team. Defaults to 30,000 milliseconds.
    pub dispose_timeout_ms: Option<u32>,
    /// Bound on stopping an owned worker before releasing its slot. Defaults to 30,000 milliseconds.
    pub close_timeout_ms: Option<u32>,
    /// Message channels and permissions. Disabled by default.
    pub message_board: Option<ManagedMessageBoardOptions>,
    /// Maximum number of addresses, including the lead. Defaults to no additional limit.
    pub max_members: Option<u32>,
    /// Whether to expose team tools as needed. Enabled on lean teams by default.
    pub progressive_tool_disclosure: Option<bool>,
    /// Shared notes and prompt budget. Disabled by default.
    pub memory: Option<TeamMemoryOptions>,
    /// Give members a shared task board and allow peer calls. Disabled by default.
    pub collaboration: Option<CollaborationOptions>,
    /// Message retention and wait policy. Evicts oldest first by default.
    pub mailbox: MailboxOptions,
    /// Role options in model schema order. No roles by default.
    pub roles: Vec<WorkerRole>,
    /// Guidance for the lead. Proactive by default.
    pub delegation_mode: DelegationMode,
    /// Worker controls before restrictions. Defaults to reporting only.
    pub worker_team_tools: WorkerTeamTools,
    /// Exclude these tools from lead tool inheritance. Does not affect an explicit template.
    pub lead_only_tools: BTreeSet<String>,
    /// Whether workers generated from the lead inherit its tools. Defaults to true. Ignored for explicit templates.
    pub inherit_lead_tools: Option<bool>,
    /// Default initial history. A fresh session unless overridden.
    pub default_spawn_context: SpawnContext,
    /// Worker specialization limit in UTF-8 bytes. Defaults to 8192.
    pub max_specialty_bytes: Option<u32>,
    /// Accept progress reports. Off by default in a resident team.
    pub progress_updates: bool,
    /// Timing and delivery limits used when enabled. Defaults to [super::TeamProgressOptions].
    pub progress_limits: super::TeamProgressOptions,
    /// Cap on a task in UTF-8 bytes. Defaults to 65,536.
    pub max_task_bytes: Option<u32>,
    /// Dependency report byte limit. Defaults to 8192.
    pub max_dependency_report_bytes: Option<u32>,
    /// Pending inputs per team. Defaults to 64.
    pub max_pending_inputs: Option<u32>,
    /// Timeout in milliseconds for starting a worker. Absent by default.
    pub spawn_timeout_ms: Option<u32>,
    /// Require text from completed workers. Defaults to false.
    pub require_worker_text: bool,
    /// Instructions and tool names. Defaults to lean.
    pub model_tool_surface: ModelToolSurface,
    /// Conflict policy. Defaults to rejecting overlaps.
    pub write_scope_policy: WriteScopePolicy,
}

/// Defaults to evicting the oldest records first.
pub type MailboxOverflow = super::super::coordinator::delivery::Overflow;

/// Per-team bounds checked by the coordinator on admission.
#[derive(Clone, Copy, Debug, Default)]
pub struct MailboxOptions {
    /// Per-result byte limit on remote deliveries, default 1 MiB.
    pub max_linked_result_bytes: Option<u32>,
    /// Per-member metadata limit, default 8 KiB.
    pub max_metadata_bytes: Option<u32>,
    /// Deadline including time in the send queue, in milliseconds. None by default.
    pub operation_timeout_ms: Option<u32>,
    /// Maximum framed message size in UTF-8 bytes. Defaults to 65,536.
    pub max_message_bytes: Option<u32>,
    /// Maximum retained records. Defaults to 10,000.
    pub max_messages: Option<u32>,
    /// Total mailbox budget in bytes. Defaults to 64 MiB.
    pub max_mailbox_bytes: Option<u32>,
    /// Behavior when the mailbox is full. Defaults to evicting the oldest records.
    pub overflow: MailboxOverflow,
    /// Timeout for a worker wait in milliseconds. No team override by default.
    pub wait_timeout_ms: Option<u32>,
    /// Lower bound on requested waits in milliseconds. Defaults to 10,000.
    pub min_wait_timeout_ms: Option<u32>,
}

/// One retained message in delivery order. Content includes the team header.
#[derive(Clone, Debug)]
pub struct AgentMessageRecord {
    /// Remote reply. Absent for local messages.
    pub result: Option<super::LinkedAgentResult>,
    /// Message identity used in the team header.
    pub id: String,
    /// Team that owns this record.
    pub team_id: String,
    /// Sender's address.
    pub sender: String,
    /// Sender's agent id.
    pub sender_agent_id: String,
    /// Target's address.
    pub target: String,
    /// Target's agent id.
    pub target_agent_id: String,
    /// Quiet or waking delivery.
    pub delivery: super::Delivery,
    /// Framed content in the order delivered.
    pub content: Vec<crate::model::ContentBlock>,
    /// Recorded delivery status.
    pub status: &'static str,
    /// Creation time as an ISO 8601 timestamp.
    pub created_at: String,
}

/// Message body for a named teammate. The team supplies the sender's identity and framing.
pub enum AgentMessage {
    /// One text block.
    Text(String),
    /// Nonempty list of content blocks. The coordinator validates them before delivery.
    Blocks(Vec<crate::model::ContentBlock>),
}

impl From<String> for AgentMessage {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<&str> for AgentMessage {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<Vec<crate::model::ContentBlock>> for AgentMessage {
    fn from(blocks: Vec<crate::model::ContentBlock>) -> Self {
        Self::Blocks(blocks)
    }
}

/// Receipt for a local delivery accepted by the coordinator.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendAgentMessageResult {
    /// Remote reply. Absent for local messages.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<super::LinkedAgentResult>,
    /// Id of the delivered message.
    pub message_id: String,
    /// Local acceptance status.
    pub status: &'static str,
    /// Delivery mode used by this message.
    pub delivery: super::Delivery,
    /// Local destination address.
    pub target: String,
}

fn parse<'a, T: serde::Deserialize<'a>>(label: &'a str) -> Option<T> {
    T::deserialize(serde::de::value::StrDeserializer::<serde::de::value::Error>::new(label)).ok()
}

impl WorkerTeamTools {
    /// Decode a worker access label. An unknown explicit setting grants full access before role restrictions.
    pub fn from_name(label: &str) -> Self {
        parse(label).unwrap_or(Self::Full)
    }
}

impl ModelToolSurface {
    /// Recognize a wire label. Missing and unrecognized settings select the lean surface.
    pub fn from_name(label: &str) -> Option<Self> {
        parse(label)
    }
}

impl WriteScopePolicy {
    /// Recognize a wire label. Missing and unrecognized settings use the default policy.
    pub fn from_name(label: &str) -> Option<Self> {
        parse(label)
    }
}

/// Enable managed collaboration and its shared task board. No collaboration by default.
#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollaborationOptions {
    /// Peer turns per ordered member pair. Defaults to eight.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_peer_turns_per_pair: Option<u64>,
    /// How long the lead waits for unfinished work. Defaults to the worker timeout if set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub join_timeout_ms: Option<u64>,
    /// Retained tasks, including completed tasks. Defaults to 128.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tasks: Option<u64>,
    /// Maximum size of a serialized task, in bytes. Defaults to 16 KiB.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_task_bytes: Option<u64>,
    /// Maximum size of the serialized board, in bytes. Defaults to one MiB.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_board_bytes: Option<u64>,
}

impl CollaborationOptions {
    pub(in crate::run_engine::session::team_sessions) fn settings(
        self,
        worker_timeout: Option<u32>,
    ) -> Result<serde_json::Value, crate::run_engine::agent::Error> {
        let mut settings =
            serde_json::to_value(self).map_err(|error| crate::run_engine::agent::Error::config(error.to_string()))?;
        if let (Some(object), Some(ms)) = (settings.as_object_mut(), worker_timeout) {
            object.insert("workerTimeoutMs".into(), ms.into());
        }
        Ok(settings)
    }
}

pub use crate::run_engine::session::managed_request::Fork as SpawnFork;
pub use crate::team::board::{
    CollaborationBoardSnapshot, CollaborationTaskView, CreateCollaborationTask, Status as CollaborationTaskStatus,
    Task as CollaborationTask, TaskFilter, UpdateCollaborationTask,
};
pub use crate::team::forum::{
    BoardAnswer, BoardChannels, BoardQuery, Channel as ManagedBoardChannel, ChannelAccess, ListPosts,
    ManagedMessageBoardOptions, PostList, PostPage, PostPreview, Posted, ReadPost, Subscription as BoardSubscription,
    SubscriptionState, Write as BoardPost,
};
pub use crate::team::memory::{
    Kind as ManagedMemoryKind, Note as ManagedMemoryNote, Record as ManagedMemoryEntry, TeamMemoryOptions,
    TeamStoreOptions,
};

impl super::Team {
    /// Detached snapshot of shared team notes in insertion order.
    pub fn memory(&self) -> Result<Vec<ManagedMemoryEntry>, super::Error> {
        self.state
            .0
            .managed
            .as_ref()
            .and_then(|owner| owner.memory.as_ref())
            .map(|mem| mem.records())
            .ok_or_else(|| super::Error::host("team memory unavailable"))
    }
}

impl super::Team {
    /// Install a lead note in an in-memory team. Bound teams use [super::Team::store_step].
    pub fn consolidate(&mut self, note: ManagedMemoryNote, at: super::Moment) -> Result<(), super::Error> {
        let owner = self
            .state
            .0
            .managed
            .as_mut()
            .ok_or_else(|| super::Error::host("team memory unavailable"))?;
        if owner.memory.as_ref().is_some_and(|memory| memory.durable()) {
            return Err(super::Error::host("team memory requires a store receipt"));
        }
        owner.consolidate(note, &at.at).map(drop).map_err(super::Error::host)
    }
}
