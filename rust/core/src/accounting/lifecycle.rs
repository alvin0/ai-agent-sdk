//! Lifecycle state for one run. The host keeps spans and report payloads.
#[derive(Default)]
pub struct RunLifecycle {
    operations: Vec<Option<Status>>,
    tool_calls: f64,
    bytes: f64,
    closed: bool,
    integrity_unknown: bool,
}

#[derive(Clone, Copy)]
enum Status {
    Success,
    Error,
    Aborted,
    Rejected,
    Unknown,
}

impl Status {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "success" => Some(Self::Success),
            "error" => Some(Self::Error),
            "aborted" => Some(Self::Aborted),
            "rejected" => Some(Self::Rejected),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Error => "error",
            Self::Aborted => "aborted",
            Self::Rejected => "rejected",
            Self::Unknown => "unknown",
        }
    }
}

impl RunLifecycle {
    pub fn closed(&self) -> bool {
        self.closed
    }

    pub fn close(&mut self) {
        self.closed = true;
    }

    pub fn defect(&mut self) {
        self.integrity_unknown = true;
    }

    pub fn final_status<'a>(&self, input: &'a str) -> &'a str {
        if self.integrity_unknown { "unknown" } else { input }
    }

    pub fn reserve_tool(&mut self, limit: f64) -> bool {
        if self.tool_calls >= limit {
            return false;
        }
        self.tool_calls += 1.0;
        true
    }

    pub fn charge(&mut self, bytes: f64, limit: f64) -> bool {
        let total = self.bytes + bytes;
        if total > limit {
            return false;
        }
        self.bytes = total;
        true
    }

    pub fn record_operation(&mut self) -> u32 {
        let index = u32::try_from(self.operations.len()).unwrap_or(u32::MAX);
        self.operations.push(None);
        index
    }

    pub fn operation_status(&self, index: u32) -> Option<&'static str> {
        self.operations
            .get(index as usize)
            .copied()
            .flatten()
            .map(Status::as_str)
    }

    pub fn valid_status(status: &str) -> bool {
        Status::parse(status).is_some()
    }

    pub fn end_operation(&mut self, index: u32, status: &str) {
        if let Some(operation) = self.operations.get_mut(index as usize) {
            *operation = Status::parse(status);
        }
    }

    pub fn close_open_operation(&mut self, index: u32) -> bool {
        let Some(operation @ None) = self.operations.get_mut(index as usize) else {
            return false;
        };
        *operation = Some(Status::Unknown);
        self.defect();
        true
    }
}
