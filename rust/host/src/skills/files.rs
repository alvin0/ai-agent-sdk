//! Feed the filesystem reader into the same catalog as application plugins.
use super::{
    FileReference, FileSystemSkillProviderPlugin, Skill, SkillCatalogSnapshot, SkillError, SkillLookupOptions,
    SkillProviderListOptions, SkillProviderPlugin, SkillReference,
};

impl FileSystemSkillProviderPlugin {
    fn lookup(&self, options: SkillLookupOptions, allowed: Option<Vec<String>>) -> Self {
        let mut provider = self.clone();
        provider.0.files = provider.0.files.for_lookup(options.cwd, allowed);
        provider
    }
}

impl SkillProviderPlugin for FileSystemSkillProviderPlugin {
    fn id(&self) -> &str {
        self.id()
    }

    async fn list(&self, options: SkillProviderListOptions) -> Result<SkillCatalogSnapshot, SkillError> {
        self.lookup(options.lookup, options.allowed_skill_ids)
            .list()
            .await?
            .try_into()
    }

    async fn load(&self, reference: SkillReference, options: SkillLookupOptions) -> Result<Option<Skill>, SkillError> {
        let Ok(item) = FileReference::try_from(reference) else {
            return Ok(None);
        };
        self.lookup(options, None).load(&item).await
    }

    async fn read_resource(
        &self,
        reference: SkillReference,
        path: String,
        options: SkillLookupOptions,
    ) -> Result<Option<String>, SkillError> {
        let Ok(item) = FileReference::try_from(reference) else {
            return Ok(None);
        };
        self.lookup(options, None).read_resource(&item, &path).await
    }
}
