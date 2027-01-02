//! Per-generation catalogs. Provider I/O is owned by the run driving discovery.
use super::{Cancel, Definition, Error, HookBatch, JsonSession, RequestTemplate, Session};
use crate::{
    run_engine::{Completion, Effect, EffectId, lifecycle_hooks::skills::Input},
    skill::{
        AgentSkillOptions, SkillTool, SkillTools,
        prepare::Port,
        provider::{Restore, RuntimeSkillCatalog, SavedSkill, SavedSkills},
    },
};
use std::{sync::Arc, time::Duration};

pub(super) struct State {
    batch: Option<Box<Batch>>,
    catalog: Option<RuntimeSkillCatalog>,
    pending: Option<Arc<SavedSkills>>,
    options: AgentSkillOptions,
}

fn render(options: &AgentSkillOptions, catalog: &RuntimeSkillCatalog, base: &str) -> Result<String, Error> {
    options
        .render_catalog(base, &catalog.summaries())
        .map_err(|err| Error::host(err.to_string()))
}

impl State {
    pub(super) fn render(&self, base: &str) -> Result<String, Error> {
        match &self.catalog {
            Some(catalog) => render(&self.options, catalog, base),
            None => Ok(base.into()),
        }
    }

    pub(super) fn open(definition: &Definition, pending: Option<SavedSkills>) -> Result<Option<Box<Self>>, Error> {
        let settings = definition.skills.as_deref();
        let catalog = settings.map(|sources| sources.open()).transpose()?.flatten();
        if catalog.is_none() && pending.as_ref().is_none_or(|s| s.activated.is_empty()) {
            return Ok(None);
        }
        for saved in pending.iter().flat_map(|list| &list.activated) {
            let SavedSkill::Reference(reference) = saved else {
                continue;
            };
            let owner = catalog
                .as_ref()
                .ok_or_else(|| Error::config(crate::skill::provider::SkillCatalogError::MissingProvider.to_string()))?;
            owner
                .validate_reference_owner(reference)
                .map_err(|err| Error::config(err.to_string()))?;
        }
        let options = settings.map(|config| config.options.clone()).unwrap_or_default();
        Ok(Some(Box::new(Self {
            batch: None,
            catalog,
            pending: pending.map(Arc::new),
            options,
        })))
    }

    pub(super) fn saved(&self) -> Option<SavedSkills> {
        self.pending
            .as_deref()
            .cloned()
            .or_else(|| self.catalog.as_ref().map(RuntimeSkillCatalog::save))
            .filter(|skills| !skills.activated.is_empty())
    }
}

/// A discovery and restore operation. Dropping unfinished work cancels the provider and clears activations.
pub struct DiscoverSkills {
    catalog: Option<RuntimeSkillCatalog>,
    options: AgentSkillOptions,
    pending: Option<Arc<SavedSkills>>,
    cancel: Cancel,
    completed: bool,
}

impl Drop for DiscoverSkills {
    fn drop(&mut self) {
        if !self.completed {
            self.cancel.cancel("skill discovery interrupted");
            if let Some(catalog) = &self.catalog {
                catalog.clear_activations();
            }
        }
    }
}

impl DiscoverSkills {
    /// Overall deadline of the skill operation. By default only the run deadline applies.
    pub fn timeout(&self) -> Option<Duration> {
        self.options
            .operation_timeout_ms
            .map(|ms| Duration::from_millis(ms.into()))
    }

    /// Discover, restore and render the prompt for this invocation, keeping call overrides.
    pub async fn perform(mut self, mut template: RequestTemplate) -> Result<RequestTemplate, Error> {
        let definition = &template.definition;
        let pending = self
            .pending
            .as_deref()
            .map(|snapshot| snapshot.activated.as_slice())
            .unwrap_or_default();
        Restore {
            agent: &definition.id,
            catalog: self.catalog.as_ref(),
            pending,
        }
        .prepare()
        .await
        .map_err(|err| Error::host(err.to_string()))?;
        let Some(catalog) = &self.catalog else {
            return Ok(template);
        };
        let text = render(&self.options, catalog, &definition.instructions)?;
        let prompt = JsonSession::compose_system(
            text,
            (definition.mode.name(), definition.can_ask()),
            definition.commentary.name(),
            template.overlay.as_deref(),
        )?;
        template.replace_system(prompt.into());
        self.completed = true;
        Ok(template)
    }
}

/// Preparation required before a manual summary can check its prefix.
pub(crate) enum Preparation {
    Ready,
    Discover,
    DiscoverAndReport,
}

impl Preparation {
    pub(crate) fn manual(discovery: bool, accounting: bool) -> Self {
        match (discovery, accounting) {
            (false, _) => Self::Ready,
            (true, false) => Self::Discover,
            (true, true) => Self::DiscoverAndReport,
        }
    }
}

impl Session {
    /// Resolve current and restored skills before manual compaction, even on an empty journal.
    /// No discovery is needed without a configured source or pending activations.
    pub fn compaction_skills(&self) -> Option<DiscoverSkills> {
        match Preparation::manual(self.has_skills(), false) {
            Preparation::Ready => None,
            Preparation::Discover | Preparation::DiscoverAndReport => self.discovery(),
        }
    }

    /// Bind executable controls for this generation, or none when no sources were configured.
    pub fn skill_tools(&self) -> Option<[SkillTool; 3]> {
        let state = self.skills.as_ref()?;
        Some(SkillTools::validated(state.catalog.clone()?, state.options.clone()).definitions())
    }

    /// Discover once per run after session-start handlers and before prompt submission.
    pub fn discover_skills(&self) -> Option<DiscoverSkills> {
        self.state.ready_for_skills().then(|| self.discovery()).flatten()
    }

    fn discovery(&self) -> Option<DiscoverSkills> {
        let state = self.skills.as_ref()?;
        let cancel = Cancel::new();
        Some(DiscoverSkills {
            catalog: state.catalog.clone().map(|c| c.with_cancel(cancel.clone())),
            pending: state.pending.clone(),
            options: state.options.clone(),
            cancel,
            completed: false,
        })
    }

    /// Release pending snapshot data after successful discovery.
    pub fn skills_prepared(&mut self) {
        if let Some(state) = &mut self.skills {
            state.pending = None;
        }
    }

    /// Deliver each newly active reference once. Supply no receipt to begin each activation wave.
    pub fn skill_hooks(&mut self, run: &str, answer: Option<Completion>) -> Result<Option<HookBatch>, Error> {
        let Some(catalog) = self.skills.as_deref().and_then(|s| s.catalog.as_ref()) else {
            return Ok(None);
        };
        if self.state.lifecycle.is_none() {
            return Ok(None);
        }
        let input = Input::typed(answer, || catalog.activated_summaries())?;
        let place = self
            .state
            .active
            .as_ref()
            .and_then(|run| run.run.lifecycle.as_ref()?.begun);
        self.state
            .activation_action(input)?
            .batch(self.lifecycle_id(), run, place)
    }
}

impl Session {
    /// Whether this session needs discovery or restore work.
    pub fn has_skills(&self) -> bool {
        self.skills.is_some()
    }

    /// Deliver activations between the application batch callback and PostToolBatch.
    pub fn activated_skills(&mut self, run: &str, receipts: &super::Receipts) -> Result<Option<HookBatch>, Error> {
        if self
            .skills
            .as_ref()
            .and_then(|state| state.batch.as_ref())
            .is_some_and(|b| b.accepts(receipts))
        {
            self.skill_hooks(run, None)
        } else {
            Ok(None)
        }
    }
}

// The engine awaits one batch receipt. Keep its lifecycle wave until both the optional
// turn handler and all InstructionsLoaded callbacks have succeeded.
struct Batch {
    id: EffectId,
    post: Option<Effect>,
}

impl Batch {
    fn accepts(&self, receipts: &super::Receipts) -> bool {
        matches!(receipts.replies.as_slice(),[Completion::HookComplete{id,hook:None}] if *id==self.id)
    }
}

impl State {
    pub(super) fn defer_post_batch(&mut self, packet: &mut super::Packet) {
        let [
            Effect::AfterToolBatch {
                id,
                late,
                invoke,
                hook,
                position: Some(position),
                calls,
            },
        ] = packet.effects.as_mut_slice()
        else {
            return;
        };
        let post = hook.take().map(|wave| Effect::AfterToolBatch {
            id: *id,
            late: *late,
            invoke: false,
            hook: Some(wave),
            position: Some(*position),
            calls: if *invoke { calls.clone() } else { std::mem::take(calls) },
        });
        self.batch = Some(Box::new(Batch { id: *id, post }));
    }

    pub(super) fn cancel_batch(&mut self) {
        self.batch = None;
    }

    pub(super) fn after_activation(&mut self, receipts: &super::Receipts) -> Option<super::Packet> {
        let batch = self.batch.take()?;
        if !batch.accepts(receipts) {
            return None;
        }
        Some(super::Packet {
            effects: vec![batch.post?],
            hook: None,
            estimate_usage: None,
            events: Vec::new(),
            model_wait_ms: None,
            end: None,
        })
    }
}
