//! Shared defaults for team admission and delivery. One place is reserved for the lead.
pub(crate) const ID_LABEL: &str = "team id";
pub(crate) const ID_LIMIT: u32 = 1024;
pub(crate) const MEMBERS: u32 = 8;
pub(crate) const MESSAGE_BYTES: u32 = 64 * 1024;
pub(crate) const LINKED_RESULT_BYTES: u32 = 1024 * 1024;
pub(crate) const MESSAGES: u32 = 10_000;
pub(crate) const MAILBOX_BYTES: u32 = 64 * 1024 * 1024;
pub(crate) const METADATA_BYTES: u32 = 8 * 1024;

pub(crate) const DELIVERY: [(&str, u32); 6] = [
    ("maxMembers", MEMBERS),
    ("maxMessageBytes", MESSAGE_BYTES),
    ("maxLinkedResultBytes", LINKED_RESULT_BYTES),
    ("maxMessages", MESSAGES),
    ("maxMailboxBytes", MAILBOX_BYTES),
    ("maxMetadataBytes", METADATA_BYTES),
];

pub(crate) fn wait_minimum<T: PartialOrd>(minimum: T, cap: Option<T>) -> T {
    cap.filter(|limit| *limit < minimum).unwrap_or(minimum)
}

pub(crate) const OBSERVER_MS: u32 = 1_000;
