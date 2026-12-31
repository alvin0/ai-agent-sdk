//! Resolve the installed program context renderers as a single effect wave.
use super::{AgentRun, CONTEXT_SECTION_PRODUCER_PREFIX, Catalog, ContextWave, Effect, Fault, Phase, Reply, Step, scan};
use crate::run_engine::{model_catalog, observation::hooks::Hook, program::context::section_name, trace};

impl AgentRun {
    pub(super) fn fixed_program_contexts(&mut self, step: &mut Step) -> Result<(), Fault> {
        let sections = self
            .programs
            .as_ref()
            .and_then(|program| program.sections.as_deref())
            .ok_or(Fault::InvalidConfig)?;
        let names = sections.iter().map(|section| section.name.clone()).collect();
        let replies = sections
            .iter()
            .map(|section| match &section.text {
                Some(text) => Reply::Set {
                    state: super::Contents {
                        revision: text.clone(),
                        text: text.clone(),
                    },
                },
                None => Reply::Retract,
            })
            .collect();
        self.phase = Phase::ProgramContexts { names };
        self.program_contexts(step, replies)
    }

    pub(in crate::run_engine) fn context_catalog(
        &mut self,
        step: &mut Step,
        (id, snapshot): (crate::run_engine::EffectId, model_catalog::Snapshot),
    ) -> Result<(), Fault> {
        if !snapshot.paired {
            if snapshot.catalog_ref.is_some() {
                return Err(Fault::CompletionKind);
            }
            let tools = snapshot.program_facts.as_deref().ok_or(Fault::InvalidConfig)?;
            return self.resolve_catalog(step, tools);
        }
        if !self.can_pair_catalog() {
            return Err(Fault::CompletionKind);
        }
        // Preserve every effect ordinal and phase transition. The host has
        // already performed the second read, whose facts can be different.
        self.resolve_catalog(step, &[])?;
        if !matches!(
            step.effects.as_slice(),
            [Effect::CaptureModelCatalog {
                context_only: false,
                ..
            }]
        ) {
            return Err(Fault::CompletionKind);
        }
        step.effects.clear();
        let mut model = snapshot;
        model.paired = false;
        self.apply_model_catalog(step, id, model)
    }

    // No user hook, compaction, transcript edit or session publication may
    // intervene between the context and model snapshots.
    pub(super) fn can_pair_catalog(&self) -> bool {
        self.capture_request_catalog
            && !self.config.hooks.needs_before_step()
            && self.lifecycle.is_none()
            && self.maintenance.is_none()
            && self.deep.is_none()
            && !self.session_operations
            && self.empty_sections()
    }

    fn empty_sections(&self) -> bool {
        match &self.context {
            Some(wave) => wave.nodes.is_empty(),
            None => !self.history.iter().any(|m| super::section_message(m).is_some()),
        }
    }

    fn resolve_catalog(
        &mut self,
        step: &mut Step,
        tools: &[crate::run_engine::program::ToolFacts],
    ) -> Result<(), Fault> {
        let program = self.programs.as_ref().ok_or(Fault::InvalidConfig)?;
        let requests = program.contexts(tools);
        if requests.is_empty() {
            return self.after_context(step);
        }
        if tools.is_empty() && self.empty_sections() {
            // Reserve the renderer and retraction IDs without allocating
            // requests' message IDs, a context wave, or a reply vector.
            self.next_id()?;
            for request in requests {
                self.next_id()?;
                self.hear_program(&request.name, &Reply::Retract);
            }
            return self.after_context(step);
        }
        self.phase = Phase::ProgramContexts {
            names: requests.iter().map(|request| request.name.clone()).collect(),
        };
        // Retractions have no host effect. Reserve the same ID so any
        // resulting history writes keep their original message IDs.
        let id = self.next_id()?;
        if requests.iter().all(|request| request.absent()) {
            return self.program_contexts(step, requests.iter().map(|_| Reply::Retract).collect());
        }
        step.effects.push(Effect::ResolveProgramContexts { id, requests });
        Ok(())
    }

    fn hear_program(&mut self, name: &str, reply: &Reply) {
        self.hear_section(section_name(name), reply);
    }

    /// Each section is a hook of the run, also one that no callback of the application resolves.
    pub(super) fn hear_section(&mut self, section: String, reply: &Reply) {
        self.imply_hook(Hook::ContextSection(
            format!("{CONTEXT_SECTION_PRODUCER_PREFIX}{section}").into(),
        ));
        if let Some(failure) = reply.failure() {
            let error = failure.data();
            self.fail_implied(failure.code(), error);
        }
    }

    pub(in crate::run_engine) fn program_contexts(
        &mut self,
        step: &mut Step,
        replies: Vec<Reply>,
    ) -> Result<(), Fault> {
        let Phase::ProgramContexts { names } = &self.phase else {
            return Err(Fault::CompletionKind);
        };
        if names.len() != replies.len() {
            return Err(Fault::CompletionCount);
        }
        let Phase::ProgramContexts { names } = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        if self.context.is_none() {
            self.context = Some(Box::new(ContextWave {
                catalog: Catalog::default(),
                nodes: scan(&self.history),
                programs: vec![],
                retired: vec![],
                next: 0,
                touches: vec![],
            }));
        }
        for (name, reply) in names.into_iter().zip(replies) {
            self.hear_program(&name, &reply);
            let effect = self.next_id()?;
            let id = trace::message_id(
                b"agent-sdk context section\0",
                self.config.trace_id.as_bytes(),
                u64::from(effect.0),
            );
            let wave = self.context.as_mut().ok_or(Fault::CompletionKind)?;
            if let Some(write) = wave.program_write(&name, reply, id) {
                self.commit_context(step, write);
            }
        }
        self.after_context(step)
    }
}
