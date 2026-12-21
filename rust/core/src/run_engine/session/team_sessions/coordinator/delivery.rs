//! Team mailbox and wait admission limits.
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DeliveryLimits {
    pub(super) wait_timeout_ms: Option<u32>,
    pub(super) min_wait_timeout_ms: u32,
    pub(super) max_messages: u32,
    pub(super) max_members: Option<u32>,
    pub(super) max_metadata_bytes: u32,
    pub(super) max_linked_result_bytes: u32,
    pub(super) operation_timeout_ms: Option<u32>,
    pub(super) max_mailbox_bytes: u32,
    pub(super) mailbox_overflow: Overflow,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Overflow {
    Reject,
    #[default]
    EvictOldest,
}

impl Default for DeliveryLimits {
    fn default() -> Self {
        Self {
            wait_timeout_ms: None,
            min_wait_timeout_ms: 10_000,
            max_messages: 10_000,
            max_members: None,
            max_metadata_bytes: 8 * 1024,
            max_linked_result_bytes: 1024 * 1024,
            operation_timeout_ms: None,
            max_mailbox_bytes: 64 * 1024 * 1024,
            mailbox_overflow: Overflow::EvictOldest,
        }
    }
}

impl DeliveryLimits {
    pub(super) fn valid(&self) -> bool {
        let max_timer = crate::leaf::constants::MAX_TIMER_MS;
        self.max_messages > 0
            && self.max_members.is_none_or(|value| value > 0)
            && self.max_metadata_bytes > 0
            && self.max_linked_result_bytes > 0
            && self
                .operation_timeout_ms
                .is_none_or(|milliseconds| (1..=max_timer).contains(&milliseconds))
            && self.max_mailbox_bytes > 0
            && (1..=max_timer).contains(&self.min_wait_timeout_ms)
            && self
                .wait_timeout_ms
                .is_none_or(|millis| (1..=max_timer).contains(&millis))
    }

    pub(super) fn mailbox(&self) -> crate::run_engine::session::team_sessions::mailbox::Mailbox {
        crate::run_engine::session::team_sessions::mailbox::Mailbox::new(
            f64::from(self.max_messages),
            f64::from(self.max_mailbox_bytes),
            matches!(self.mailbox_overflow, Overflow::EvictOldest),
        )
    }
}
