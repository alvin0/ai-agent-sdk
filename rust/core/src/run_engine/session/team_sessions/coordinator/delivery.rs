//! Team mailbox and wait admission limits.
use serde::{Deserialize, Deserializer};

/// A limit that a team never reaches is as good as the greatest one.
pub(super) fn saturated<'de, D: Deserializer<'de>>(input: D) -> Result<u32, D::Error> {
    u64::deserialize(input).map(|limit| u32::try_from(limit).unwrap_or(u32::MAX))
}

fn saturated_option<'de, D: Deserializer<'de>>(input: D) -> Result<Option<u32>, D::Error> {
    saturated(input).map(Some)
}

#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine::session::team_sessions) struct DeliveryLimits {
    pub(super) depth: u64,
    pub(super) parent_team_id: Option<String>,
    pub(in crate::run_engine::session::team_sessions) wait_timeout_ms: Option<u32>,
    pub(in crate::run_engine::session::team_sessions) min_wait_timeout_ms: u32,
    #[serde(deserialize_with = "saturated")]
    pub(super) max_messages: u32,
    #[serde(deserialize_with = "saturated_option")]
    pub(super) max_members: Option<u32>,
    #[serde(deserialize_with = "saturated")]
    pub(in crate::run_engine::session::team_sessions) max_metadata_bytes: u32,
    #[serde(deserialize_with = "saturated")]
    pub(in crate::run_engine::session::team_sessions) max_linked_result_bytes: u32,
    pub(in crate::run_engine::session::team_sessions) operation_timeout_ms: Option<u32>,
    #[serde(deserialize_with = "saturated")]
    pub(super) max_mailbox_bytes: u32,
    pub(super) mailbox_overflow: Overflow,
}

/// Policy for a new message that would fill the mailbox beyond its count or byte budget.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Overflow {
    /// Refuse delivery without removing accepted messages.
    Reject,
    /// Drop earlier records in order. This is the default.
    #[default]
    EvictOldest,
}

use crate::team::defaults;
impl Default for DeliveryLimits {
    fn default() -> Self {
        Self {
            depth: 0,
            parent_team_id: None,
            wait_timeout_ms: None,
            min_wait_timeout_ms: super::super::resident::DEFAULT_MIN_WAIT_TIMEOUT_MS,
            max_messages: defaults::MESSAGES,
            max_members: None,
            max_metadata_bytes: defaults::METADATA_BYTES,
            max_linked_result_bytes: defaults::LINKED_RESULT_BYTES,
            operation_timeout_ms: None,
            max_mailbox_bytes: defaults::MAILBOX_BYTES,
            mailbox_overflow: Overflow::EvictOldest,
        }
    }
}

impl DeliveryLimits {
    pub(in crate::run_engine::session::team_sessions) fn resident(
        options: super::super::resident::MailboxOptions,
        max_members: Option<u32>,
    ) -> Self {
        let defaults = Self::default();
        Self {
            max_members,
            max_metadata_bytes: options.max_metadata_bytes.unwrap_or(defaults.max_metadata_bytes),
            max_linked_result_bytes: options
                .max_linked_result_bytes
                .unwrap_or(defaults.max_linked_result_bytes),
            operation_timeout_ms: options.operation_timeout_ms,
            max_messages: options.max_messages.unwrap_or(defaults.max_messages),
            max_mailbox_bytes: options.max_mailbox_bytes.unwrap_or(defaults.max_mailbox_bytes),
            min_wait_timeout_ms: options.min_wait_timeout_ms.unwrap_or(defaults.min_wait_timeout_ms),
            wait_timeout_ms: options.wait_timeout_ms,
            mailbox_overflow: options.overflow,
            ..defaults
        }
    }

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

    pub(in crate::run_engine::session::team_sessions) fn mailbox(
        &self,
    ) -> crate::run_engine::session::team_sessions::mailbox::Mailbox {
        crate::run_engine::session::team_sessions::mailbox::Mailbox::new(
            f64::from(self.max_messages),
            f64::from(self.max_mailbox_bytes),
            matches!(self.mailbox_overflow, Overflow::EvictOldest),
        )
    }
}
