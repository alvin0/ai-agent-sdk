use super::super::{
    flow::{self, Action, Kind, Port, Resource},
    ownership,
    sdk::{ResourceSummary, Skill, validate_skill_resource_path},
};
use super::{
    ActivatedSkillSnapshot, Activation, Entry, Handle, RuntimeSkillCatalog, SkillCatalogError, SkillError,
    SkillReference, Source, errors::ResultOf, revision,
};
use std::sync::Arc;

impl RuntimeSkillCatalog {
    pub(super) fn check_signal(&self) -> ResultOf<()> {
        if let Some(reason) = self.options.cancel.reason() {
            return Err(SkillCatalogError::Cancelled(reason.into()));
        }
        Ok(())
    }

    fn entry(&self, id: &str) -> Option<Arc<Entry>> {
        self.current().entries.get(id).cloned()
    }

    /// Fetch the current definition without activating it. Discover lazy sources on first lookup.
    pub async fn load(&self, id: &str) -> ResultOf<Option<Skill>> {
        let mut lookup = Lookup::new(self, id);
        self.cancelable(lookup.load()).await?;
        Ok(lookup.skill)
    }

    /// Load a definition and publish its manifest only if the selected revision is still current.
    pub async fn activate(&self, id: &str) -> ResultOf<Option<Skill>> {
        let mut lookup = Lookup::new(self, id);
        self.cancelable(lookup.activate()).await?;
        Ok(lookup.skill)
    }

    /// Fetch one path advertised by a loaded skill. Reject paths outside the skill.
    pub async fn read_resource(&self, id: &str, path: &str) -> ResultOf<Option<String>> {
        let mut lookup = Lookup::new(self, id);
        lookup.path = path;
        self.cancelable(lookup.read()).await?;
        Ok(lookup.content)
    }

    pub(super) fn owner(&self, saved: &ActivatedSkillSnapshot) -> ResultOf<usize> {
        saved.validate()?;
        let provider = &saved.reference.provider;
        let sources = self.inner.config.sources.iter().enumerate().map(|(index, source)| {
            let plugin = match source {
                Source::Plugin(port) => Some(port.id.clone()),
                _ => None,
            };
            Ok::<_, SkillCatalogError>((index, plugin))
        });
        ownership::find_owner(provider, sources)?.ok_or(SkillCatalogError::MissingProvider)
    }

    /// Check an external snapshot against installed provider identities. No I/O occurs.
    pub fn validate_reference_owner(&self, saved: &ActivatedSkillSnapshot) -> ResultOf<ActivatedSkillSnapshot> {
        self.owner(saved)?;
        Ok(saved.clone())
    }

    /// Restore an active revision after rechecking its owner, identity and resource root.
    pub async fn restore_reference(&self, saved: &ActivatedSkillSnapshot) -> ResultOf<Skill> {
        let mut lookup = Lookup::new(self, &saved.reference.id);
        lookup.saved = Some(saved);
        self.cancelable(lookup.restore()).await?;
        lookup.skill.ok_or(SkillCatalogError::UnavailableReference)
    }
}

struct Lookup<'a> {
    catalog: &'a RuntimeSkillCatalog,
    id: &'a str,
    path: &'a str,
    saved: Option<&'a ActivatedSkillSnapshot>,
    entry: Option<Arc<Entry>>,
    owner: Option<usize>,
    manifest: Option<Vec<ResourceSummary>>,
    skill: Option<Skill>,
    content: Option<String>,
}

impl<'a> Lookup<'a> {
    fn new(catalog: &'a RuntimeSkillCatalog, id: &'a str) -> Self {
        Self {
            catalog,
            id,
            path: "",
            saved: None,
            entry: None,
            owner: None,
            manifest: None,
            skill: None,
            content: None,
        }
    }
    fn source(&self, index: usize) -> ResultOf<&'a Source> {
        self.catalog
            .inner
            .config
            .sources
            .get(index)
            .ok_or(SkillCatalogError::InvalidReference)
    }
    fn selected(&self) -> ResultOf<&Entry> {
        self.entry.as_deref().ok_or(SkillCatalogError::InvalidReference)
    }
    fn saved(&self) -> ResultOf<&'a ActivatedSkillSnapshot> {
        self.saved.ok_or(SkillCatalogError::InvalidReference)
    }

    async fn plugin(&mut self, source: usize, reference: SkillReference) -> ResultOf<bool> {
        let Source::Plugin(port) = self.source(source)? else {
            return Err(SkillCatalogError::InvalidReference);
        };
        self.skill = port.effects.load(reference, self.catalog.options.clone()).await?;
        self.catalog.check_signal()?;
        Ok(self.skill.is_some())
    }

    async fn legacy(&mut self) -> ResultOf<()> {
        let Some(entry) = &self.entry else { return Ok(()) };
        let (Source::Provider(port), Handle::Candidate(candidate)) = (self.source(entry.source)?, &entry.handle) else {
            return Err(SkillCatalogError::InvalidReference);
        };
        let loaded = port
            .effects
            .load(candidate.clone(), self.catalog.options.clone())
            .await?;
        self.catalog.check_signal()?;
        if let Some(skill) = loaded {
            self.skill = Some(ownership::resolve(skill, &entry.summary, Kind::Legacy)?);
        }
        Ok(())
    }

    fn resolve(&mut self, restoring: bool) -> ResultOf<()> {
        let skill = self.skill.take().ok_or(SkillCatalogError::UnavailableReference)?;
        if restoring {
            let reference = self.saved()?.reference.clone();
            let mut summary = skill.summary.clone();
            summary.id = reference.id.clone();
            summary.source = reference.source.clone();
            summary.provider = reference.provider.clone();
            self.entry = Some(Arc::new(Entry {
                summary,
                source: self.owner.ok_or(SkillCatalogError::InvalidReference)?,
                handle: Handle::Reference(reference),
            }));
        }
        self.skill = Some(ownership::resolve(skill, &self.selected()?.summary, Kind::Plugin)?);
        Ok(())
    }

    fn publish(&self, restoring: bool) -> ResultOf<()> {
        self.catalog.check_signal()?;
        let entry = self.entry.as_ref().ok_or(SkillCatalogError::InvalidReference)?;
        let skill = self.skill.as_ref().ok_or(SkillCatalogError::UnavailableReference)?;
        let saved = match &entry.handle {
            Handle::Reference(reference) => Some(ActivatedSkillSnapshot {
                reference: reference.clone(),
                resource_base: skill.summary.resource_base.clone(),
            }),
            _ => None,
        };
        let mut current = self.catalog.current();
        if restoring {
            current.entries.insert(self.id.into(), entry.clone());
        } else if !revision::same(Some(entry), current.entries.get(self.id)) {
            return Err(SkillError(flow::changed(self.id)).into());
        }
        current.active.insert(
            self.id.into(),
            Activation {
                manifest: skill.resource_manifest.clone(),
                saved,
            },
        );
        Ok(())
    }

    async fn external(&mut self) -> ResultOf<()> {
        let row = self.selected()?;
        let path = self.path.to_owned();
        let options = self.catalog.options.clone();
        let result = match (self.source(row.source)?, &row.handle) {
            (Source::Provider(port), Handle::Candidate(item)) => port.effects.read(item.clone(), path, options).await?,
            (Source::Plugin(port), Handle::Reference(reference)) => {
                port.effects.read(reference.clone(), path, options).await?
            }
            _ => None,
        };
        self.catalog.check_signal()?;
        if let Some(text) = &result {
            ownership::resource(self.path, text)?
        }
        self.content = result;
        Ok(())
    }

    fn advertised(&self) -> bool {
        let Ok(found) = ownership::advertised(
            self.skill.as_ref().map(|skill| &skill.resource_manifest),
            || Ok::<_, std::convert::Infallible>(self.manifest.as_ref()),
            |rows| Ok(rows.iter().any(|row| row.path == self.path)),
        );
        found
    }

    fn direct(&mut self) {
        if let Some(Handle::Direct(skill)) = self.entry.as_deref().map(|row| &row.handle) {
            self.skill = Some(Skill::clone(skill));
        }
    }

    async fn restoration(&mut self, action: Action) -> ResultOf<bool> {
        let saved = self.saved()?;
        match action {
            Action::ReferenceOwner => {
                self.owner = Some(self.catalog.owner(saved)?);
                return Ok(true);
            }
            Action::LoadReference => {
                let owner = self.owner.ok_or(SkillCatalogError::InvalidReference)?;
                return self.plugin(owner, saved.reference.clone()).await;
            }
            Action::ResolveReference => self.resolve(true)?,
            Action::SameResource => {
                return Ok(self
                    .skill
                    .as_ref()
                    .is_some_and(|row| row.summary.resource_base == saved.resource_base));
            }
            Action::Publish => self.publish(true)?,
            Action::Unavailable => return Err(SkillCatalogError::UnavailableReference),
            _ => return Err(SkillCatalogError::InvalidReference),
        }
        Ok(false)
    }
}

impl Port for Lookup<'_> {
    type Error = SkillCatalogError;
    fn id(&self) -> &str {
        self.id
    }
    fn fault(&self, _: &'static str, message: String) -> Self::Error {
        SkillError(message).into()
    }

    async fn step(&mut self, action: Action) -> ResultOf<bool> {
        let catalog = self.catalog;
        match action {
            Action::CheckSignal => catalog.check_signal()?,
            Action::Discovered => return Ok(catalog.current().discovered),
            Action::NeedsDiscovery => return Ok(catalog.inner.config.needs_discovery()),
            Action::Discover => {
                catalog.discover().await?;
            }
            Action::Direct => self.direct(),
            Action::LoadPlugin => {
                let row = self.selected()?;
                let Handle::Reference(reference) = &row.handle else {
                    return Err(SkillCatalogError::InvalidReference);
                };
                return self.plugin(row.source, reference.clone()).await;
            }
            Action::ResolvePlugin => self.resolve(false)?,
            Action::LoadLegacy => self.legacy().await?,
            Action::Select => self.entry = catalog.entry(self.id),
            Action::SameRevision => return Ok(revision::same(self.entry.as_ref(), catalog.entry(self.id).as_ref())),
            Action::Activate => self.publish(false)?,
            Action::ValidatePath => validate_skill_resource_path(self.path, self.id)?,
            Action::Active => return Ok(catalog.is_activated(self.id)),
            Action::Advertised => return Ok(self.advertised()),
            Action::Embedded => {
                self.content = self
                    .skill
                    .as_ref()
                    .and_then(|skill| skill.read_resource(self.path))
                    .map(String::from);
                return Ok(self.content.is_some());
            }
            Action::ReadPlugin | Action::ReadLegacy => self.external().await?,
            _ => return self.restoration(action).await,
        }
        Ok(false)
    }

    async fn entry(&mut self) -> ResultOf<Kind> {
        self.entry = self.catalog.entry(self.id);
        Ok(match self.entry.as_deref().map(|entry| &entry.handle) {
            Some(Handle::Direct(_)) => Kind::Direct,
            Some(Handle::Reference(_)) => Kind::Plugin,
            _ => Kind::Legacy,
        })
    }

    async fn resource(&mut self) -> ResultOf<Resource> {
        self.entry = self.catalog.entry(self.id);
        self.manifest = self.catalog.activated_resources(self.id);
        self.direct();
        let handle = self.selected()?;
        let source = self.source(handle.source)?;
        let runtime = matches!(source, Source::Plugin(_));
        Ok(Resource {
            has_direct: self.skill.is_some(),
            has_manifest: self.manifest.is_some(),
            has_legacy_reader: matches!(source,Source::Provider(port) if port.effects.direct_reader()),
            runtime,
            has_runtime_reader: runtime,
        })
    }

    async fn loaded_id(&mut self) -> ResultOf<Option<String>> {
        Ok(self.skill.as_ref().map(|skill| skill.summary.id.clone()))
    }

    async fn load_selected(&mut self) -> ResultOf<bool> {
        self.skill = self.catalog.load(self.id).await?;
        Ok(self.skill.is_some())
    }
}
