//! Bounded A2A stream accounting and result selection over normalized event facts.

const TASK: u32 = 1;
const MESSAGE: u32 = 2;
const STATUS_UPDATE: u32 = 3;
const ARTIFACT_UPDATE: u32 = 4;

const UNDEFINED: u32 = 0;
const NULL: u32 = 1;
const COMPLETED: u32 = 2;

const ID_UNKNOWN: u32 = 0;
const ID_EMPTY: u32 = 1;

const MISSING: u32 = 0;
const MESSAGE_ONLY: u32 = 1;
const MESSAGE_TASK: u32 = 2;
const TASK_ONLY: u32 = 3;
const UPDATES_ONLY: u32 = 4;
const NEEDS_ID: u32 = 5;

const SUCCEEDED: u32 = 8;
const ARTIFACT_TEXT: u32 = 16;
const STATUS_TEXT: u32 = 32;

#[derive(Debug)]
pub struct A2AStream {
    max_events: f64,
    max_bytes: f64,
    events: f64,
    bytes: f64,
    status: u32,
    task_status: Option<u32>,
    message: bool,
    artifact_text: bool,
    status_text: bool,
}

impl A2AStream {
    #[must_use]
    pub fn new(max_events: f64, max_bytes: f64) -> Self {
        Self {
            max_events,
            max_bytes,
            events: 0.0,
            bytes: 0.0,
            status: UNDEFINED,
            task_status: None,
            message: false,
            artifact_text: false,
            status_text: false,
        }
    }

    pub fn event(&mut self, bytes: f64) -> u32 {
        self.events += 1.0;
        self.bytes += bytes;
        if self.events > self.max_events {
            1
        } else if self.bytes > self.max_bytes {
            2
        } else {
            0
        }
    }

    pub fn observe(&mut self, kind: u32, status: u32, has_text: bool) {
        match kind {
            TASK => {
                self.task_status = Some(status);
                self.status = status;
            }
            MESSAGE => self.message = true,
            STATUS_UPDATE => {
                self.status = status;
                self.status_text |= has_text;
            }
            ARTIFACT_UPDATE => self.artifact_text |= has_text,
            _ => {}
        }
    }

    #[must_use]
    pub fn result(&self, task_id: u32) -> u32 {
        let kind = self.kind(task_id);
        let status = if kind == TASK_ONLY && (self.status == UNDEFINED || self.status == NULL) {
            self.task_status.unwrap_or(UNDEFINED)
        } else {
            self.status
        };
        let success = if status == COMPLETED { SUCCEEDED } else { 0 };
        let text = if self.artifact_text {
            ARTIFACT_TEXT
        } else if self.status_text {
            STATUS_TEXT
        } else {
            0
        };
        kind | success | text
    }

    fn kind(&self, task_id: u32) -> u32 {
        if self.message && self.status == UNDEFINED {
            return MESSAGE_ONLY;
        }
        if !self.message && self.task_status.is_some() {
            return TASK_ONLY;
        }
        if task_id == ID_UNKNOWN {
            return NEEDS_ID;
        }
        match (self.message, task_id == ID_EMPTY) {
            (true, true) => MESSAGE_ONLY,
            (true, false) => MESSAGE_TASK,
            (false, true) => MISSING,
            (false, false) => UPDATES_ONLY,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admits_exact_limits_and_prioritizes_event_overflow() {
        let mut stream = A2AStream::new(2.0, 10.0);
        assert_eq!(stream.event(10.0), 0);
        assert_eq!(stream.event(1.0), 2);
        assert_eq!(stream.event(1.0), 1);
    }

    #[test]
    fn selects_message_task_and_streamed_text_in_order() {
        let mut stream = A2AStream::new(10.0, 100.0);
        assert_eq!(stream.result(ID_UNKNOWN), NEEDS_ID);
        assert_eq!(stream.result(ID_EMPTY), MISSING);
        stream.observe(MESSAGE, UNDEFINED, false);
        assert_eq!(stream.result(ID_UNKNOWN), MESSAGE_ONLY);
        stream.observe(STATUS_UPDATE, COMPLETED, true);
        assert_eq!(stream.result(2), MESSAGE_TASK | SUCCEEDED | STATUS_TEXT);
        stream.observe(ARTIFACT_UPDATE, UNDEFINED, true);
        stream.observe(STATUS_UPDATE, 3, true);
        assert_eq!(stream.result(2), MESSAGE_TASK | ARTIFACT_TEXT);
    }

    #[test]
    fn falls_back_to_original_task_state_only_when_current_status_is_nullish() {
        let mut stream = A2AStream::new(10.0, 100.0);
        stream.observe(TASK, COMPLETED, false);
        stream.observe(STATUS_UPDATE, NULL, false);
        assert_eq!(stream.result(ID_UNKNOWN), TASK_ONLY | SUCCEEDED);
        stream.observe(STATUS_UPDATE, 3, true);
        assert_eq!(stream.result(ID_UNKNOWN), TASK_ONLY | STATUS_TEXT);
    }
}
