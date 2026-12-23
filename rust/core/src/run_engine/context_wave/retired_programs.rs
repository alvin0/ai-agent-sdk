//! Retire previously generated program declarations without a host callback.
use super::{CONTEXT_SECTION_PRODUCER_PREFIX, Registration, Write, section_message};
use crate::{
    model::Message,
    run_engine::{EffectId, trace::message_id},
};

pub(super) struct Tombstone {
    section: String,
    prior: String,
    description: String,
}

pub(super) fn find(history: &[std::sync::Arc<Message>], catalog: &[Registration]) -> Vec<Tombstone> {
    history
        .iter()
        .filter_map(|message| {
            let (section, id, current) = section_message(message)?;
            if !section.starts_with("program:") || catalog.iter().any(|definition| definition.id == section) {
                return None;
            }
            let description = text(section);
            (current != description).then(|| Tombstone {
                section: section.to_owned(),
                prior: id.to_owned(),
                description,
            })
        })
        .collect()
}

pub(super) fn text(section: &str) -> String {
    format!("The previously provided '{section}' context no longer applies.")
}

impl Tombstone {
    pub(super) fn still_granted(&self, names: &[String]) -> bool {
        names
            .iter()
            .any(|name| crate::run_engine::program::context::section_name(name) == self.section)
    }

    pub(super) fn write(self, trace: &str, effect: EffectId) -> Write {
        Write {
            producer: format!("{CONTEXT_SECTION_PRODUCER_PREFIX}{}", self.section),
            prior: Some(self.prior),
            id: message_id(b"agent-sdk context section\0", trace.as_bytes(), u64::from(effect.0)),
            text: self.description,
        }
    }
}
