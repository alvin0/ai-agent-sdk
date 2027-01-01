//! Caller policy for a named team. The managed driver uses the same mailbox and observation limits.
use super::{
    super::{
        coordinator::delivery::DeliveryLimits,
        resident::{MailboxOptions, MailboxOverflow, TeamObserver},
    },
    Connected, Error, Moment, Roster, Timeline, defaults, team,
};
use std::time::Duration;

/// Addresses, message retention and deadlines for an independent team.
#[derive(Clone, Debug)]
pub struct AgentTeamOptions {
    /// Address limit, including remote members. Eight by default.
    pub max_members: Option<u32>,
    /// Admission and wait limits. This team rejects additional messages on overflow by default.
    pub mailbox: MailboxOptions,
    /// Nesting level in snapshots and events. Defaults to zero.
    pub depth: u64,
    /// Optional parent team in snapshots and events.
    pub parent_team_id: Option<String>,
    /// Maximum time to dispose or cancel a member. Defaults to 30 seconds.
    pub dispose_timeout_ms: Option<u32>,
    /// Maximum time to wait for an agent event observer. Defaults to one second.
    pub observer_timeout_ms: Option<u32>,
}

impl Default for AgentTeamOptions {
    fn default() -> Self {
        Self {
            max_members: None,
            mailbox: MailboxOptions {
                overflow: MailboxOverflow::Reject,
                ..Default::default()
            },
            depth: 0,
            parent_team_id: None,
            dispose_timeout_ms: None,
            observer_timeout_ms: None,
        }
    }
}

impl AgentTeamOptions {
    fn limits(&self) -> Result<DeliveryLimits, Error> {
        let mut limits = DeliveryLimits::resident(self.mailbox, self.max_members);
        let values = [
            self.max_members,
            self.mailbox.max_message_bytes,
            self.mailbox.max_linked_result_bytes,
            self.mailbox.max_messages,
            self.mailbox.max_mailbox_bytes,
            self.mailbox.max_metadata_bytes,
        ];
        for ((label, _), value) in defaults::DELIVERY.into_iter().zip(values) {
            if let Some(value) = value {
                team::validation::positive(Some(u64::from(value)), label).map_err(|e| Error::config(e.message))?;
            }
        }
        for ms in [
            limits.operation_timeout_ms,
            limits.wait_timeout_ms,
            self.mailbox.min_wait_timeout_ms,
        ] {
            super::super::resident::cleanup::checked(ms)?;
        }
        limits.min_wait_timeout_ms = defaults::wait_minimum(limits.min_wait_timeout_ms, limits.wait_timeout_ms);
        Ok(limits)
    }
}

impl Connected {
    /// Open a local team. All limits are checked before any sessions are attached.
    pub fn configured(id: String, now: Moment, options: AgentTeamOptions) -> Result<Self, Error> {
        team::validate_team_id(&id).map_err(|e| Error::config(e.message))?;
        let limits = options.limits()?;
        let mut timeline = Timeline::new(now.elapsed_ms);
        timeline.ancestry.depth = options.depth;
        timeline.ancestry.parent_team_id = options.parent_team_id;
        let dispose_ms = super::super::resident::cleanup::checked(options.dispose_timeout_ms)?;
        let timeout = options
            .observer_timeout_ms
            .map(|ms| Duration::from_millis(u64::from(ms)));
        Ok(Self {
            peers: Default::default(),
            roster: Roster::new(id.clone(), f64::from(options.max_members.unwrap_or(defaults::MEMBERS))),
            id,
            graph: Default::default(),
            last_message: 0,
            listening: false,
            events: Vec::new(),
            closed: false,
            disposal: Default::default(),
            members: Default::default(),
            mailbox: limits.mailbox(),
            timeline,
            limits,
            dispose_ms,
            max_message_bytes: options.mailbox.max_message_bytes.unwrap_or(defaults::MESSAGE_BYTES),
            observer_timeout: TeamObserver::timeout(timeout)?,
        })
    }

    /// Agent event delivery bound, one second unless configured.
    pub fn observer_timeout(&self) -> Duration {
        self.observer_timeout
    }

    /// Maximum framed input size. Defaults to 64 KiB.
    pub fn message_byte_limit(&self) -> u32 {
        self.max_message_bytes
    }

    /// Return the bounds for generated wait schemas. No upper bound by default.
    pub fn wait_limits(&self) -> (u32, Option<u32>) {
        (self.limits.min_wait_timeout_ms, self.limits.wait_timeout_ms)
    }
}
