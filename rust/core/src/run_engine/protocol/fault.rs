use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fault {
    InvalidConfig,
    InvalidInputMessage,
    InvalidMemory,
    MemoryCapacity { message: String },
    LifecycleStopped { message: String },
    LifecycleRouteDenied { message: String },
    EventBufferOverflow,
    InvalidHistoryLimits,
    InvalidHistorySnapshot,
    InvalidHistoryContent { message: String },
    HistoryEntries { limit: u64 },
    HistoryEntryBytes { limit: u64 },
    HistoryBytes { limit: u64 },
    AlreadyStarted,
    Finished,
    CompletionCount,
    CompletionOrder,
    CompletionKind,
    IdExhausted,
    InvalidModelOutput,
    InvalidToolCall,
    HostFailure,
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidHistoryLimits => f.write_str("invalid history limits"),
            Self::InvalidHistorySnapshot => f.write_str("invalid history snapshot"),
            Self::MemoryCapacity { message }
            | Self::InvalidHistoryContent { message }
            | Self::LifecycleStopped { message }
            | Self::LifecycleRouteDenied { message } => f.write_str(message),
            Self::HistoryEntries { limit } => write!(f, "history reached its {limit}-entry limit"),
            Self::HistoryEntryBytes { limit } => {
                write!(f, "{}{limit}-byte limit", crate::history::storage::ENTRY_PREFIX)
            }
            Self::HistoryBytes { limit } => write!(f, "history reached its {limit}-byte limit"),
            _ => write!(f, "Agent run engine: {self:?}"),
        }
    }
}

impl std::error::Error for Fault {}

impl Fault {
    /// The history takes no more entries.
    pub(in crate::run_engine) fn is_history_limit(&self) -> bool {
        matches!(
            self,
            Self::HistoryEntries { .. } | Self::HistoryEntryBytes { .. } | Self::HistoryBytes { .. }
        )
    }
}
