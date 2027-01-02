//! Install sources at definition or session scope. A copied definition shares provider handles only.
use super::{AgentBuilder, SessionBuilder, Tools, agent};
use crate::skills::{
    AgentSkillOptions, AgentSkills, Skill, SkillCatalogDiagnostic, SkillProvider, SkillProviderPlugin,
};
use std::sync::Arc;

pub(super) async fn discover(
    request: agent::DiscoverSkills,
    template: agent::RequestTemplate,
) -> Result<agent::RequestTemplate, crate::Error> {
    let timeout = request.timeout();
    let task = request.perform(template);
    match timeout {
        Some(limit) => tokio::time::timeout(limit, task)
            .await
            .map_err(|_| crate::Error::deadline())?,
        None => task.await,
    }
}

impl AgentBuilder {
    fn skill_settings(&mut self) -> &mut AgentSkills {
        self.definition.skills.get_or_insert_default()
    }

    /// Replace the source list on a copied definition. Keeps the current allowlist and catalog options.
    /// Pass an empty list to start over with skill_provider or skill_plugin.
    pub fn skills(mut self, skills: impl IntoIterator<Item = Skill>) -> Self {
        self.skill_settings().clear_sources();
        skills.into_iter().fold(self, Self::skill)
    }

    /// Add one inline skill. No definitions are installed by default.
    pub fn skill(mut self, skill: Skill) -> Self {
        self.skill_settings().configure(|sources| sources.skill(skill));
        self
    }

    /// Add a provider that loads candidates. No providers are installed by default.
    pub fn skill_provider(mut self, provider: impl SkillProvider) -> Self {
        self.skill_settings().configure(|sources| sources.provider(provider));
        self
    }

    /// Add a versioned provider. References can be restored in another session using the same plugin.
    pub fn skill_plugin(mut self, plugin: impl SkillProviderPlugin) -> Self {
        self.skill_settings().configure(|sources| sources.plugin(plugin));
        self
    }

    /// Restrict discovery to named skills. Unrestricted by default. An empty list disables skills.
    pub fn skill_ids(mut self, ids: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.skill_settings()
            .configure(|sources| sources.allowed_skill_ids(ids));
        self
    }

    /// Replace the default catalog, prompt and tool budgets.
    pub fn skill_options(mut self, options: AgentSkillOptions) -> Self {
        self.skill_settings().options = options;
        self
    }
}

impl SessionBuilder {
    fn skill_settings(&mut self) -> &mut AgentSkills {
        Arc::make_mut(&mut self.agent.definition).skills.get_or_insert_default()
    }

    /// Append a session-local definition. Inherits the agent's allowlist and budgets.
    pub fn skill(mut self, skill: Skill) -> Self {
        self.skill_settings().configure(|sources| sources.skill(skill));
        self
    }

    /// Add a candidate source to this session only. The default uses only the agent sources.
    pub fn skill_provider(mut self, provider: impl SkillProvider) -> Self {
        self.skill_settings().configure(|sources| sources.provider(provider));
        self
    }

    /// Add a versioned provider to this session only, including when restoring its snapshots.
    pub fn skill_plugin(mut self, plugin: impl SkillProviderPlugin) -> Self {
        self.skill_settings().configure(|sources| sources.plugin(plugin));
        self
    }

    /// Supply the working directory for discovery and resource reads. No directory by default.
    pub fn skill_cwd(mut self, cwd: impl Into<String>) -> Self {
        self.skill_settings().cwd = Some(cwd.into());
        self
    }

    /// Fail on invalid discovery records instead of skipping them. Off by default.
    pub fn strict_skill_candidates(mut self, enabled: bool) -> Self {
        self.skill_settings()
            .configure(|sources| sources.strict_candidates(enabled));
        self
    }

    /// Listen for rejected candidates. No observer is installed by default.
    pub fn on_skill_diagnostic(mut self, listen: impl Fn(SkillCatalogDiagnostic) + Send + Sync + 'static) -> Self {
        self.skill_settings().configure(|sources| sources.on_diagnostic(listen));
        self
    }
}

pub(super) fn attach(session: &agent::Session, tools: &mut Arc<Tools>) {
    use crate::Tool;
    if let Some(controls) = session.skill_tools() {
        for tool in controls {
            Arc::make_mut(tools).insert(tool.schema().name, Arc::new(tool));
        }
    }
}
