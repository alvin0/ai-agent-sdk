//! Retire previously generated program declarations without a host callback.
use super::{CONTEXT_SECTION_PRODUCER_PREFIX, Registration, Write, section_message};
use crate::{
    model::Message,
    run_engine::{AgentRun, EffectId, Fault, Step, program::context::section_name, trace::message_id},
};
use std::sync::Arc;

pub(super) struct Tombstone {
    section: String,
    prior: String,
    description: String,
}

/// The names of the program sections that the history still shows.
pub(super) fn sections(history: &[Arc<Message>], catalog: &[Registration]) -> Vec<String> {
    let mut names = Vec::new();
    for message in history {
        let Some((section, ..)) = section_message(message) else {
            continue;
        };
        let known = names.iter().any(|name| name == section) || catalog.iter().any(|item| item.id == section);
        if section.starts_with("program:") && !known {
            names.push(section.to_owned());
        }
    }
    names
}

pub(super) fn find(history: &[Arc<Message>], sections: &[String]) -> Vec<Tombstone> {
    if sections.is_empty() {
        return Vec::new();
    }
    history
        .iter()
        .filter_map(|message| {
            let (section, id, current) = section_message(message)?;
            if !sections.iter().any(|name| name == section) {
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
    fn write(self, trace: &str, effect: EffectId) -> Write {
        Write {
            producer: format!("{CONTEXT_SECTION_PRODUCER_PREFIX}{}", self.section),
            prior: Some(self.prior),
            id: message_id(b"agent-sdk context section\0", trace.as_bytes(), u64::from(effect.0)),
            text: self.description,
        }
    }
}

impl AgentRun {
    /// A program that the run no longer grants has nothing to say. Its section still counts.
    pub(super) fn retire_programs(&mut self, step: &mut Step) -> Result<(), Fault> {
        let Some(context) = &mut self.context else {
            return Ok(());
        };
        if context.programs.is_empty() {
            return Ok(());
        }
        if let Some(programs) = &self.programs {
            let granted: Vec<_> = programs.context_names().iter().map(|name| section_name(name)).collect();
            context.programs.retain(|section| !granted.contains(section));
            context.retired.retain(|retired| !granted.contains(&retired.section));
        }
        let (sections, retired) = (context.programs.clone(), std::mem::take(&mut context.retired));
        for section in sections {
            self.hear_section(section, &super::Reply::Retract);
        }
        for tombstone in retired {
            let id = self.next_id()?;
            let write = tombstone.write(&self.config.trace_id, id);
            self.commit_context(step, write);
        }
        Ok(())
    }
}
