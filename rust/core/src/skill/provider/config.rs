//! Source identities belong to the definition. Discovery, revisions and activations belong to a session.
use super::{RuntimeSkillCatalog, SkillCatalog, SkillCatalogBuilder, SkillCatalogError, SkillLookupOptions, Source};
use crate::agent_definition::definition::skill_names::{Claims, reserved};
use crate::{
    run_engine::agent::{Definition, Error, options::creation},
    skill::{AgentSkillOptions, sdk::validate_skill_id, tools::Kind},
};
use std::{fmt, sync::Arc};

/// Skill sources for an agent. By default there are no sources or allowlist.
#[derive(Clone)]
pub struct AgentSkills {
    /// Inline definitions and providers. Discovery budgets come from options.
    pub sources: SkillCatalogBuilder,
    /// Catalog, search and resource limits. Defaults to [AgentSkillOptions::default].
    pub options: AgentSkillOptions,
    /// Location for discovery and later reads. Absent by default.
    pub cwd: Option<String>,
    installed: bool,
}

impl Default for AgentSkills {
    fn default() -> Self {
        Self {
            sources: SkillCatalog::builder(),
            options: AgentSkillOptions::default(),
            cwd: None,
            installed: false,
        }
    }
}

impl fmt::Debug for AgentSkills {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentSkills")
            .field("options", &self.options)
            .field("sources", &self.sources.sources.len())
            .finish_non_exhaustive()
    }
}

impl AgentSkills {
    /// Remove the source list while preserving the allowlist, lookup options and discovery budgets.
    pub fn clear_sources(&mut self) {
        self.sources.sources.clear();
    }

    /// Append one or more sources, or set candidate policy. No discovery occurs.
    pub fn configure(&mut self, edit: impl FnOnce(SkillCatalogBuilder) -> SkillCatalogBuilder) {
        self.sources = edit(std::mem::replace(&mut self.sources, SkillCatalog::builder()));
    }

    pub(crate) fn counts(&self) -> (u32, Option<u32>) {
        let count = |n| u32::try_from(n).unwrap_or(u32::MAX);
        (
            count(self.sources.sources.len()),
            self.sources.allowed.as_ref().map(|ids| count(ids.len())),
        )
    }

    fn enabled(&self) -> bool {
        let count = |n| u64::try_from(n).unwrap_or(u64::MAX);
        creation::needs_skills(
            count(self.sources.sources.len()),
            self.sources.allowed.as_ref().map(|ids| count(ids.len())),
        )
    }

    fn check_sources(&self) -> Result<(), Error> {
        self.options.validate().map_err(|err| Error::config(err.to_string()))?;
        let mut claims = Claims::default();
        for id in self.sources.allowed.iter().flatten() {
            validate_skill_id(id).map_err(|err| Error::config(err.to_string()))?;
            claims.allowed(id).map_err(Error::config)?;
        }
        for source in &self.sources.sources {
            if let Source::Inline(skill) = source {
                skill.validate().map_err(|err| Error::config(err.to_string()))?;
                claims.source(true, &skill.summary.id).map_err(Error::config)?;
            } else if let Some(id) = source.id() {
                super::identity::Providers::default().register(id, 0).map_err(config)?;
                claims.source(false, id).map_err(Error::config)?;
            }
        }
        Ok(())
    }

    pub(crate) fn open(&self) -> Result<Option<RuntimeSkillCatalog>, Error> {
        if !self.enabled() {
            return Ok(None);
        }
        let catalog = self
            .sources
            .clone()
            .max_skills(self.options.max_skills)
            .max_catalog_bytes(self.options.max_discovery_bytes)
            .build()
            .map_err(config)?;
        Ok(Some(catalog.with_options(SkillLookupOptions {
            cwd: self.cwd.clone(),
            ..Default::default()
        })))
    }
}

fn config(err: SkillCatalogError) -> Error {
    Error::config(err.to_string())
}

impl Definition {
    pub(crate) fn check_skills(&self) -> Result<(), Error> {
        let Some(config) = &self.skills else { return Ok(()) };
        if config.installed {
            return Ok(());
        }
        config.check_sources()?;
        let sources = &config.sources;
        if crate::agent_definition::inherit::reserves_skills(sources.sources.len(), || {
            Ok::<_, Error>(sources.allowed.as_ref().map_or(0, Vec::len))
        })? {
            reserved(|name| self.tools.iter().any(|tool| tool.name == name)).map_err(Error::config)?;
        }
        Ok(())
    }

    /// Add the three model controls once, when resolving the session's sources.
    pub fn install_skills(&mut self) -> Result<(), Error> {
        self.check_skills()?;
        let Some(config) = &mut self.skills else { return Ok(()) };
        if !config.installed && config.enabled() {
            let controls = Kind::ORDER.map(|kind| kind.schema(config.options.operation_timeout_ms));
            self.tools = Arc::from_iter(self.tools.iter().cloned().chain(controls));
            config.installed = true;
        }
        Ok(())
    }
}

use crate::agent_definition::capabilities::{self, CapabilityIdentityConflict, Scope};

impl Definition {
    pub(crate) fn lead_layout(
        &self,
        tools: &[crate::run_engine::agent::ToolSchema],
        eager: bool,
    ) -> crate::run_engine::stage_request::LeadLayout {
        use crate::skill::tool_names::SKILL_TOOL_NAMES;
        let leading = if self.skills.as_ref().is_some_and(|config| config.installed) {
            tools.iter().position(|s| SKILL_TOOL_NAMES.contains(&s.name.as_str()))
        } else {
            None
        };
        let before = leading.unwrap_or(tools.len());
        let skills = tools
            .iter()
            .skip(before)
            .take_while(|s| SKILL_TOOL_NAMES.contains(&s.name.as_str()))
            .count();
        crate::run_engine::stage_request::LeadLayout {
            after: tools.len().saturating_sub(before).saturating_sub(skills),
            skills,
            eager,
        }
    }

    /// Check executable names before runtime binding. Additional names follow local and native tools.
    /// The skill controls are reserved only when this session can activate skills.
    pub fn check_identities<'a>(
        &'a self,
        additional: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), CapabilityIdentityConflict> {
        let extra = Vec::from_iter(additional);
        if !self.session_options().check_names(!extra.is_empty()) {
            return Ok(());
        }
        let settings = self.skills.as_deref();
        let enabled = settings.is_some_and(|config| !config.installed && config.enabled());
        let tools = self.tools.iter().map(|tool| tool.name.as_str()).collect();
        let native = self.native_tools.iter().map(|tool| tool.name().name()).collect();
        capabilities::validate(
            [tools, native, extra],
            capabilities::reservations(enabled),
            |scope| {
                Ok(settings
                    .into_iter()
                    .flat_map(|config| &config.sources.sources)
                    .filter_map(|source| match (source, scope) {
                        (Source::Inline(skill), Scope::Skill) => Some(skill.summary.id.as_str()),
                        (_, Scope::Provider) => source.id(),
                        _ => None,
                    })
                    .collect())
            },
            capabilities::unique,
        )
    }
}
