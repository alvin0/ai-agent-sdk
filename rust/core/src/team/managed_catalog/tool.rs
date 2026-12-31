//! The control tools of a team, their names and how their calls run.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Tool {
    Spawn,
    SpawnBatch,
    Close,
    Send,
    List,
    Message,
    Followup,
    Wait,
    Result,
    Progress,
    DependencyResult,
    BoardChannels,
    BoardPost,
    BoardAppend,
    BoardSubscribe,
    BoardList,
    BoardRead,
    MemoryRead,
    MemoryNote,
    TaskCreate,
    TaskList,
    TaskUpdate,
}

impl Tool {
    pub(crate) const fn budget_exempt(self) -> bool {
        matches!(
            self,
            Self::TaskCreate
                | Self::TaskList
                | Self::TaskUpdate
                | Self::Close
                | Self::Send
                | Self::List
                | Self::Message
                | Self::Followup
                | Self::Wait
                | Self::Result
        )
    }

    pub(crate) const fn concurrent(self) -> bool {
        matches!(
            self,
            Self::Spawn
                | Self::SpawnBatch
                | Self::List
                | Self::Result
                | Self::Wait
                | Self::DependencyResult
                | Self::TaskCreate
                | Self::TaskList
                | Self::TaskUpdate
        )
    }

    pub(crate) const fn waits(self) -> bool {
        matches!(self, Self::Wait | Self::SpawnBatch)
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::BoardChannels => "list_channels",
            Self::BoardPost => "post",
            Self::BoardAppend => "append",
            Self::BoardSubscribe => "subscribe",
            Self::BoardList => "list_posts",
            Self::BoardRead => "read_post",
            Self::MemoryRead => "memory_read",
            Self::MemoryNote => "memory_note",
            Self::TaskCreate => "task_create",
            Self::TaskList => "task_list",
            Self::TaskUpdate => "task_update",
            Self::Spawn => "spawn_agent",
            Self::SpawnBatch => "spawn_agents",
            Self::Close => "close_agent",
            Self::Send => "send_input",
            Self::List => "list_agents",
            Self::Message => "send_message",
            Self::Followup => "followup_task",
            Self::Wait => "wait_agents",
            Self::Result => "get_agent_result",
            Self::Progress => "progress_updates",
            Self::DependencyResult => "read_dependency_result",
        }
    }
}

impl Tool {
    pub(crate) const fn is_memory(self) -> bool {
        matches!(self, Self::MemoryNote | Self::MemoryRead)
    }
    pub(crate) const fn initial(self) -> bool {
        self.is_board()
            || matches!(
                self,
                Self::Spawn | Self::SpawnBatch | Self::MemoryNote | Self::MemoryRead
            )
    }
}
